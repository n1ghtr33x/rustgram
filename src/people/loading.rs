//! Asks Telegram for what a profile shows, page by page where there is much.

use crate::kit::lang::t;
use crate::{
    groups::manage::{is_member, users},
    media::viewer::Shot,
    messages::rich::{Entity, Kind, Link},
    people::profile::{BIRTHDAY, NAMES, Profile, Section},
    telegram::{
        model::{self, Message},
        requests,
        td::{CHANNELS, birthday, convert, photo_media, section_filter},
    },
    ui::Rustgram,
};
use gpui::Context;
use tdlib_rs::{
    enums::{
        BasicGroupFullInfo, BlockList, Chat, ChatMembers, ChatPhotos, Chats, Count, FoundChatMessages, MessageContent,
        Messages, SearchMessagesFilter, Supergroup, SupergroupFullInfo, SupergroupMembersFilter, TextEntities, User, UserFullInfo, UserType,
    },
    functions, types,
};

/// How many members and photos come at once
const MANY: i32 = 100;

/// The members of a group as the profile lists them
#[derive(Default)]
pub struct Crowd {
    pub find: Option<gpui::Entity<crate::kit::input::TextInput>>,
    pub query: String,
    /// What the search has found
    pub found: Vec<i64>,
    /// Bots that get every message
    pub readers: Vec<i64>,
    /// How many of them have been asked for, and whether there are more
    asked: i32,
    more: bool,
    loading: bool,
}

/// How old somebody is, if the year is known, and whether today is the day
fn age(date: &types::Birthdate, (year, month, day): (i64, u32, u32)) -> (Option<i64>, bool) {
    let (own_month, own_day) = (date.month as u32, date.day as u32);
    let years = year - date.year as i64 - i64::from((month, day) < (own_month, own_day));
    ((date.year > 0 && years >= 0).then_some(years), (own_month, own_day) == (month, day))
}

/// BirthdayValueText and BirthdayLabelText
pub fn birthday_line(date: &types::Birthdate, today: (i64, u32, u32)) -> (String, &'static str) {
    use crate::kit::lang::{t, tf, tn};
    let (years, now) = age(date, today);
    let words = birthday(date);
    if now {
        let words = tf("lng_info_birthday_today", &[("emoji", "🎂"), ("date", &words)]);
        let words = match years {
            Some(years) => tn("lng_info_birthday_today_years", years, &[("date", &words)]).replace('\n', " "),
            None => words,
        };
        return (words, t("lng_info_birthday_today_label"));
    }
    let words = match years {
        Some(years) => tn("lng_info_birthday_years", years, &[("date", &words)]),
        None => words,
    };
    (words, t(BIRTHDAY))
}

fn today() -> (i64, u32, u32) {
    model::civil(model::day(model::now()))
}

/// The names that a person, bot, group or channel can be found by
fn names(found: Option<types::Usernames>) -> Vec<String> {
    found.map(|names| names.active_usernames).unwrap_or_default()
}

/// What came for a profile
#[derive(Default)]
struct Page {
    lines: Vec<(String, &'static str)>,
    about: Vec<Entity>,
    names: Vec<String>,
    gifts: i32,
    /// A channel that takes gifts
    giftable: bool,
    blocked: bool,
    personal: i64,
    post: Option<types::Message>,
    tunes: i32,
    groups: Vec<i64>,
    common: i32,
    photos: Vec<types::ChatPhoto>,
    /// The photo that the user has set for the person, and the public one
    marked: [Option<types::ChatPhoto>; 2],
    members: Vec<types::ChatMember>,
    readers: Vec<i64>,
    more: bool,
}

impl Page {
    /// What a bot, group or channel says about itself: TDLib gives the bare
    /// text, and finds the links in it when it is asked to. Only a bot has
    /// commands there: AboutWithEntities.
    async fn describe(&mut self, text: String, bot: bool, client: i32) {
        if text.is_empty() {
            return;
        }
        let found = functions::get_text_entities(text.clone(), client).await;
        let entities = found.map_or(Vec::new(), |TextEntities::TextEntities(found)| found.entities);
        self.about = requests::entities(&types::FormattedText { text: text.clone(), entities });
        self.about.retain(|entity| bot || !matches!(entity.kind, Kind::Link(Link::Command(_))));
        self.lines.push((text, t("own_description")));
    }
}

/// The links of a made-up text: names, tags and addresses are words here.
fn demo_links(text: &str) -> Vec<Entity> {
    let mut found = Vec::new();
    for word in text.split([' ', ',', '.'].as_slice()).filter(|word| word.len() > 1) {
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let link = match word.as_bytes()[0] {
            b'@' => Link::Mention(word.to_string()),
            b'#' => Link::Tag(word.to_string()),
            b'/' => Link::Command(word.to_string()),
            _ if word.starts_with("https://") => {
                let end = text[start..].find([' ', ',']).map_or(text.len(), |end| start + end);
                let url = Link::Url(text[start..end].to_string());
                found.push(Entity { range: start..end, kind: Kind::Link(url) });
                continue;
            }
            _ => continue,
        };
        found.push(Entity { range: start..start + word.len(), kind: Kind::Link(link) });
    }
    found
}

/// Adds the ones that are not there yet.
fn add_new(list: &mut Vec<i64>, more: impl Iterator<Item = i64>) {
    for id in more {
        if !list.contains(&id) {
            list.push(id);
        }
    }
}

async fn person(user: i64, client: i32) -> Page {
    let mut page = Page::default();
    // Without a chat there is nothing to count or to write to.
    let _ = functions::create_private_chat(user, false, client).await;
    if let Ok(User::User(found)) = functions::get_user(user, client).await {
        page.names = names(found.usernames);
    }
    if let Ok(UserFullInfo::UserFullInfo(info)) = functions::get_user_full_info(user, client).await {
        page.gifts = info.gift_count;
        page.marked = [info.personal_photo, info.public_photo];
        if info.first_profile_audio.is_some()
            && let Ok(tdlib_rs::enums::Audios::Audios(found)) =
                functions::get_user_profile_audios(user, 0, 1, client).await
        {
            page.tunes = found.total_count;
        }
        page.blocked = matches!(info.block_list, Some(BlockList::Main));
        if let Some(bot) = &info.bot_info {
            page.describe(bot.short_description.clone(), true, client).await;
        }
        if let Some(bio) = info.bio.filter(|bio| !bio.text.is_empty()) {
            page.about = requests::entities(&bio);
            page.lines.push((bio.text, t("lng_bio_placeholder")));
        }
        if let Some(date) = info.birthdate {
            page.lines.push(birthday_line(&date, today()));
        }
        if info.personal_chat_id != 0
            && let Ok(Chat::Chat(channel)) = functions::get_chat(info.personal_chat_id, client).await
        {
            page.personal = channel.id;
            page.post = channel.last_message;
            if page.post.is_none()
                && let Ok(Messages::Messages(found)) =
                    functions::get_chat_history(channel.id, 0, 0, 1, false, client).await
            {
                page.post = found.messages.into_iter().flatten().next();
            }
        }
        if let Some(info) = &info.business_info {
            page.lines.extend(crate::groups::boosts::company(info));
        }
        if let Some(note) = info.note.filter(|note| !note.text.is_empty()) {
            page.lines.push((note.text, t(crate::settings::account::NOTE)));
        }
        page.common = info.group_in_common_count;
        if page.common > 0
            && let Ok(Chats::Chats(found)) = functions::get_groups_in_common(user, 0, MANY, client).await
        {
            page.groups = found.chat_ids;
        }
    }
    if let Ok(ChatPhotos::ChatPhotos(found)) = functions::get_user_profile_photos(user, 0, MANY, client).await {
        page.photos = found.photos;
    }
    page
}

/// Which of the members are bots that get every message
async fn readers(members: &[types::ChatMember], client: i32) -> Vec<i64> {
    let mut found = Vec::new();
    for (id, _) in users(members) {
        if let Ok(User::User(user)) = functions::get_user(id, client).await
            && matches!(&user.r#type, UserType::Bot(bot) if bot.can_read_all_group_messages)
        {
            found.push(id);
        }
    }
    found
}

async fn group(id: i64, client: i32) -> Page {
    let mut page = Page::default();
    if id < CHANNELS {
        let group = CHANNELS - id;
        if let Ok(Supergroup::Supergroup(found)) = functions::get_supergroup(group, client).await {
            page.names = names(found.usernames);
        }
        if let Some(name) = page.names.first() {
            page.lines.push((format!("https://t.me/{name}"), t("lng_create_group_link")));
        }
        if let Ok(SupergroupFullInfo::SupergroupFullInfo(info)) =
            functions::get_supergroup_full_info(group, client).await
        {
            (page.gifts, page.giftable) = (info.gift_count, info.can_send_gift);
            page.describe(info.description, false, client).await;
            page.photos.extend(info.photo);
            if info.can_get_members
                && let Ok(ChatMembers::ChatMembers(found)) =
                    functions::get_supergroup_members(group, None, 0, MANY, client).await
            {
                page.more = found.members.len() as i32 == MANY;
                page.members = found.members;
            }
        }
    } else if let Ok(BasicGroupFullInfo::BasicGroupFullInfo(info)) =
        functions::get_basic_group_full_info(-id, client).await
    {
        page.describe(info.description, false, client).await;
        page.photos.extend(info.photo);
        page.members = info.members;
    }
    page.readers = readers(&page.members, client).await;
    page
}

/// A topic has only its address: LinkValue of info_profile_values.cpp
async fn topic_page(chat: i64, topic: i32, client: i32) -> Page {
    let mut page = Page::default();
    let group = CHANNELS - chat;
    if let Ok(Supergroup::Supergroup(found)) = functions::get_supergroup(group, client).await {
        page.lines.push(topic_line(names(found.usernames).first(), group, topic));
    }
    page
}

fn topic_line(name: Option<&String>, group: i64, topic: i32) -> (String, &'static str) {
    match name {
        Some(name) => (format!("https://t.me/{name}/{topic}"), t("lng_create_group_link")),
        None => (format!("https://t.me/c/{group}/{topic}"), crate::kit::lang::t("lng_info_link_topic_label")),
    }
}

/// The photos of a profile for the viewer. Those of a group are numbered after
/// `from` ones that are there already.
fn photo_shots(chat: i64, title: &str, from: usize, photos: &[types::ChatPhoto]) -> Vec<Shot> {
    let shot = |(at, photo): (usize, &types::ChatPhoto)| {
        Some(Shot {
            vanishes: false,
            chat,
            message: -((from + at) as i64) - 1,
            title: title.to_string(),
            date: photo.added_date as i64,
            caption: String::new(),
            media: photo_media(&photo.sizes, &photo.minithumbnail)?.0,
        })
    };
    photos.iter().enumerate().filter_map(shot).collect()
}

impl Rustgram {
    /// Asks Telegram for everything a profile shows, or for what the short card does.
    // ponytail: the card asks for some things that it does not show, such as the groups in common.
    pub fn load_page(&mut self, peer: i64, brief: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return self.demo_page(peer, brief, cx) };
        let user = self.chat(peer).map_or(peer, |chat| chat.peer);
        let shown = if brief { self.card.as_ref().map(|card| &card.profile) } else { self.profile.as_ref() };
        let Some((topic, since)) = shown.map(|profile| (profile.topic, profile.since)) else { return };
        let title = self.chat(peer).map(|chat| chat.title.clone());
        let title = title.or(self.people.get(&peer).map(|p| p.name.clone())).unwrap_or_default();
        if let Some(person) = self.people.get(&user) {
            self.want_files(&[person.photo], cx);
        }
        cx.spawn(async move |this, cx| {
            let mut page = match user {
                _ if topic != 0 => topic_page(user, topic, client).await,
                1.. => person(user, client).await,
                _ => group(user, client).await,
            };
            let marked = page.marked.each_ref().map(Option::is_some);
            if brief {
                let [mine, public] = std::mem::take(&mut page.marked);
                page.photos = mine.into_iter().chain(page.photos).chain(public).collect();
            }
            let mut loaded = page.photos.len();
            let members: Vec<_> = users(&page.members).collect();
            let goes_on = Self::update_profile(&this, since, cx, |this, profile, cx| {
                this.crowd_faces(&members, cx);
                profile.crowd.asked = page.members.len() as i32;
                profile.crowd.more = page.more;
                profile.crowd.readers = page.readers;
                profile.lines.extend(page.lines);
                profile.about = page.about;
                profile.names = page.names;
                profile.gifts = page.gifts;
                profile.giftable = page.giftable;
                profile.blocked = page.blocked;
                profile.personal = page.personal;
                profile.post = page.post.as_ref().map(|post| convert(post, &this.chats, &this.people));
                if page.tunes > 0 {
                    profile.counts.push((Section::Tunes, page.tunes));
                }
                if user < 0 {
                    this.known.entry(peer).or_default().statuses.extend(members);
                }
                profile.photos = photo_shots(peer, &title, 0, &page.photos);
                profile.marked = marked.into();
                profile.common = page.common.max(page.groups.len() as i32);
                if profile.common > 0 {
                    profile.counts.push((Section::Groups, profile.common));
                    profile.groups = page.groups;
                }
            });
            let _ = this.update(cx, |this, cx| {
                if brief {
                    this.card_photos(cx);
                } else if user < 0 && topic == 0 {
                    this.show_members(peer);
                    cx.notify();
                }
            });
            if !goes_on || brief {
                return;
            }
            for section in Section::SHARED {
                let topic = (topic != 0).then(|| requests::forum_topic(topic));
                let count = functions::get_chat_message_count(peer, topic, section_filter(section), false, client);
                let Ok(Count::Count(count)) = count.await else { continue };
                let goes_on = Self::update_profile(&this, since, cx, |_, profile, _| {
                    if count.count > 0 {
                        // Groups in common stay last.
                        let at = profile.counts.iter().position(|(s, _)| *s == Section::Groups);
                        let at = at.unwrap_or(profile.counts.len());
                        profile.counts.insert(at, (section, count.count));
                    }
                });
                if !goes_on {
                    return;
                }
            }
            if topic != 0 {
                return;
            }
            // The rest of the photos: all of them can be leafed through.
            let mut from = 0;
            loop {
                let more: Vec<types::ChatPhoto> = if user > 0 {
                    if loaded == 0 || !loaded.is_multiple_of(MANY as usize) {
                        break;
                    }
                    match functions::get_user_profile_photos(user, loaded as i32, MANY, client).await {
                        Ok(ChatPhotos::ChatPhotos(found)) => found.photos,
                        Err(_) => break,
                    }
                } else {
                    // A group keeps its old photos only in the messages about them.
                    let filter = Some(SearchMessagesFilter::ChatPhoto);
                    let found = functions::search_chat_messages(
                        peer, None, String::new(), None, from, 0, MANY, filter, client,
                    );
                    let Ok(FoundChatMessages::FoundChatMessages(found)) = found.await else { break };
                    from = found.next_from_message_id;
                    let photo = |message: types::Message| match message.content {
                        MessageContent::MessageChatChangePhoto(changed) => Some(changed.photo),
                        _ => None,
                    };
                    found.messages.into_iter().filter_map(photo).collect()
                };
                let empty = more.is_empty();
                let goes_on = Self::update_profile(&this, since, cx, |this, profile, _| {
                    let same = |shot: &Shot| profile.photos.iter().any(|old| old.media.file == shot.media.file);
                    let new: Vec<Shot> =
                        photo_shots(peer, &title, loaded, &more).into_iter().filter(|shot| !same(shot)).collect();
                    profile.photos.extend(new.iter().cloned());
                    this.viewer_adds_photos(peer, new);
                });
                loaded += more.len();
                if !goes_on || empty && user > 0 || user < 0 && from == 0 {
                    break;
                }
            }
        })
        .detach();
    }

    fn crowd_faces(&mut self, members: &[(i64, tdlib_rs::enums::ChatMemberStatus)], cx: &mut Context<Self>) {
        let faces: Vec<i32> = members.iter().filter_map(|(id, _)| Some(self.people.get(id)?.photo)).collect();
        self.want_files(&faces, cx);
    }

    // The members

    /// Whether the list of members goes on
    pub fn crowd_goes_on(&self, profile: &Profile) -> bool {
        profile.crowd.more && !profile.crowd.loading
    }

    /// Opens the search among the members, or closes it.
    pub fn crowd_find(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.crowd_shut() {
            return cx.notify();
        }
        let find = self.people_field(crate::kit::lang::t("lng_participant_filter"), cx);
        cx.subscribe(&find, |this, find, _: &crate::kit::input::InputEvent, cx| {
            let query = find.read(cx).text().trim().to_lowercase();
            let Some(profile) = this.profile.as_mut().filter(|profile| profile.crowd.query != query) else { return };
            profile.crowd.query = query;
            this.crowd_again(cx);
        })
        .detach();
        window.focus(&gpui::Focusable::focus_handle(&find, cx), cx);
        if let Some(profile) = &mut self.profile {
            profile.crowd.find = Some(find);
        }
        cx.notify();
    }

    /// Puts the search among the members away. Returns whether there was one.
    pub fn crowd_shut(&mut self) -> bool {
        let online = self.client().is_some();
        let Some(profile) = self.profile.as_mut().filter(|profile| profile.crowd.find.is_some()) else {
            return false;
        };
        let crowd = &mut profile.crowd;
        crowd.find = None;
        if !std::mem::take(&mut crowd.query).is_empty() {
            crowd.found.clear();
            (crowd.asked, crowd.loading, crowd.more) = (0, false, online && profile.peer < CHANNELS);
        }
        true
    }

    fn crowd_again(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = &mut self.profile else { return };
        let (peer, query) = (profile.peer, profile.crowd.query.clone());
        profile.crowd.asked = 0;
        profile.crowd.loading = false;
        // Those who are known are found at once, and all of a small group are.
        let members = profile.members.clone();
        let is = |id: &i64| {
            self.people.get(id).is_some_and(|person| {
                person.name.to_lowercase().contains(&query) || person.username.to_lowercase().starts_with(&query)
            })
        };
        let found = members.into_iter().filter(is).collect();
        let large = self.client().is_some() && peer < CHANNELS;
        if let Some(profile) = &mut self.profile {
            profile.crowd.found = found;
            profile.crowd.more = large;
        }
        cx.notify();
    }

    pub fn load_crowd(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(profile) = self.profile.as_mut().filter(|profile| profile.crowd.more && !profile.crowd.loading) else {
            return;
        };
        let Some(client) = client.filter(|_| profile.user < CHANNELS) else { return };
        let (peer, since, group) = (profile.peer, profile.since, CHANNELS - profile.user);
        let (query, from) = (profile.crowd.query.clone(), profile.crowd.asked);
        profile.crowd.loading = true;
        cx.spawn(async move |this, cx| {
            let search = types::SupergroupMembersFilterSearch { query: query.clone() };
            let filter = (!query.is_empty()).then_some(SupergroupMembersFilter::Search(search));
            let found = functions::get_supergroup_members(group, filter, from, MANY, client).await;
            let readers = match &found {
                Ok(ChatMembers::ChatMembers(found)) => readers(&found.members, client).await,
                Err(_) => Vec::new(),
            };
            Self::update_profile(&this, since, cx, |this, profile, cx| {
                // Another search, or this page has come already.
                if profile.crowd.query != query || profile.crowd.asked != from {
                    return;
                }
                profile.crowd.loading = false;
                add_new(&mut profile.crowd.readers, readers.into_iter());
                let Ok(ChatMembers::ChatMembers(found)) = found else {
                    profile.crowd.more = false;
                    return;
                };
                profile.crowd.asked += found.members.len() as i32;
                profile.crowd.more = !found.members.is_empty();
                let members: Vec<_> = users(&found.members).collect();
                this.crowd_faces(&members, cx);
                if !query.is_empty() {
                    add_new(&mut profile.crowd.found, members.iter().filter(|(_, s)| is_member(s)).map(|(id, _)| *id));
                }
                this.known.entry(peer).or_default().statuses.extend(members);
            });
            let _ = this.update(cx, |this, cx| {
                this.show_members(peer);
                cx.notify();
            });
        })
        .detach();
    }

    // The groups in common

    pub fn groups_go_on(&self, profile: &Profile) -> bool {
        (profile.groups.len() as i32) < profile.common
    }

    pub fn load_groups(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(profile) = self.profile.as_mut().filter(|profile| !profile.loading) else { return };
        let Some(client) = client else {
            profile.common = profile.groups.len() as i32;
            return;
        };
        profile.loading = true;
        let (since, user, last) = (profile.since, profile.user, profile.groups.last().copied().unwrap_or(0));
        cx.spawn(async move |this, cx| {
            let found = functions::get_groups_in_common(user, last, MANY, client).await;
            Self::update_profile(&this, since, cx, |_, profile, _| {
                profile.loading = false;
                let before = profile.groups.len();
                if let Ok(Chats::Chats(found)) = found {
                    add_new(&mut profile.groups, found.chat_ids.into_iter());
                }
                // Nothing new has come: this is all.
                if profile.groups.len() == before {
                    profile.common = before as i32;
                }
            });
        })
        .detach();
    }

    // Made-up profiles

    fn demo_page(&mut self, peer: i64, brief: bool, cx: &mut Context<Self>) {
        let user = self.chat(peer).map_or(peer, |chat| chat.peer);
        let (person, bot) = (self.is_person(peer), self.people.get(&user).is_some_and(|person| person.bot));
        let groups: Vec<i64> = self.chats.iter().filter(|chat| chat.kind == model::ChatKind::Group).map(|c| c.id).collect();
        let post = self.chat(101).and_then(|chat| chat.messages.last().cloned());
        let title = self.chat(peer).map(|chat| chat.title.clone()).unwrap_or_default();
        let shown = if brief { self.card.as_mut().map(|card| &mut card.profile) } else { self.profile.as_mut() };
        let Some(profile) = shown else { return };
        if profile.topic != 0 {
            let topic = profile.topic;
            return profile.lines.push(topic_line(None, peer, topic));
        }
        let mut about = |text: &str, what| {
            profile.about = demo_links(text);
            profile.lines.push((text.to_string(), what));
        };
        if !person {
            let link = "https://t.me/rust_every_day".to_string();
            if user == 101 {
                about("Новости языка. Чат: https://t.me/+rust_talks, архив: https://example.com/rust #rust", t("own_description"));
                profile.names = vec!["rust_every_day".into(), "rust_news".into()];
                profile.lines.insert(0, (link, t("lng_create_group_link")));
            }
        } else if bot {
            about("Погода в любом городе: /weather. Помощь: @example", t("own_description"));
        } else if user == 3 {
            about("Горы, фото и кофе ☕ Мой сайт: https://example.com/anna, канал @rust_every_day, #горы", t("lng_bio_placeholder"));
            let date = types::Birthdate { day: 14, month: 7, year: 1997 };
            profile.lines.push(birthday_line(&date, today()));
            profile.names = vec!["example".into(), "anna_vetrova".into(), "vetrova".into()];
            profile.personal = 101;
            profile.post = post;
            profile.common = groups.len() as i32;
            profile.counts.push((Section::Groups, profile.common));
            profile.groups = groups;
        }
        if person && !bot {
            profile.photos = crate::media::viewer_more::made_up_photos(peer, &title);
            profile.marked = (false, brief);
        }
        cx.notify();
    }

    /// The rest of the names: «а также @one, @two»
    pub fn profile_names<'a>(&self, profile: &'a Profile) -> &'a [String] {
        profile.names.get(1..).unwrap_or_default()
    }
}

/// The last thing that a channel has said, in one line
pub fn post_line(post: &Message) -> String {
    let text = if post.text.is_empty() { post.preview() } else { post.text.clone() };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a line can be opened by others too: a name or an address of t.me
pub fn shared_link(value: &str, what: &str) -> Option<String> {
    match value.strip_prefix('@').filter(|_| what == t(NAMES)) {
        Some(name) => Some(format!("https://t.me/{name}")),
        None => value.starts_with("https://t.me/").then(|| value.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birthdays_know_the_age() {
        let date = types::Birthdate { day: 14, month: 7, year: 1997 };
        assert_eq!(age(&date, (2026, 7, 13)), (Some(28), false));
        assert_eq!(age(&date, (2026, 7, 14)), (Some(29), true));
        assert_eq!(age(&types::Birthdate { year: 0, ..date.clone() }, (2026, 7, 14)), (None, true));
        assert_eq!(birthday_line(&date, (2026, 12, 1)).0, "14 июля 1997 (29 лет)");
    }

    #[test]
    fn made_up_texts_have_links() {
        let text = "Чат: @rust, см. https://a.example/x #тег";
        let found: Vec<&str> = demo_links(text).iter().map(|entity| &text[entity.range.clone()]).collect();
        assert_eq!(found, ["@rust", "https://a.example/x", "#тег"]);
    }

    #[test]
    fn only_public_addresses_are_shared() {
        assert_eq!(shared_link("@name", t(NAMES)).as_deref(), Some("https://t.me/name"));
        assert_eq!(shared_link("https://t.me/name", "Ссылка").as_deref(), Some("https://t.me/name"));
        assert_eq!(shared_link("@name и другие", "О себе"), None);
        assert_eq!(shared_link("79000000000", "Телефон"), None);
    }
}
