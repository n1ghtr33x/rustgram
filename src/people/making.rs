//! Making a group or channel step by step, and adding people to it:
//! GroupInfoBox and SetupChannelBox of boxes/add_contact_box.cpp,
//! boxes/peers/add_participants_box.cpp.

use crate::kit::lang::say;
use crate::{
    groups::manage::{Power, add_people, is_member},
    kit::{
        boxes::{Dialog, checkbox, label},
        icons::icon,
        input::{InputEvent, TextInput},
        lang::{t, tf, tn},
        theme::c,
    },
    media::attach,
    people::contacts::{Contacts, contacts_field, toggle},
    telegram::{
        model::{self, ChatKind},
        td::CHANNELS,
    },
    ui::Rustgram,
};
use gpui::{
    ClipboardItem, Context, Div, Entity, Focusable, ObjectFit, PathPromptOptions, Stateful, Window, div, img,
    prelude::*, px,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tdlib_rs::{
    enums::{
        self, ChatMemberStatus, CheckChatUsernameResult, CreatedBasicGroupChat, InputChatPhoto, InputFile,
        InputMessageContent, Users,
    },
    functions, types,
};

const DAY: i32 = 86400;
/// The accounts of Telegram itself: they cannot be added.
const SERVICE: [i64; 3] = [777000, 1271266957, 489000];
/// After how long new messages go, and in what words
const SPANS: [(i32, &str); 4] = [
    (0, "lng_manage_messages_ttl_never"),
    (DAY, "lng_manage_messages_ttl_after1"),
    (7 * DAY, "lng_manage_messages_ttl_after2"),
    (31 * DAY, "lng_manage_messages_ttl_after3"),
];
/// kMinUsernameLength, kMaxUsernameLength
const NAME: std::ops::RangeInclusive<usize> = 5..=32;

#[derive(Clone)]
pub enum Making {
    New(New),
    People(Adding),
    /// Whether to add them to a small group, and to show them what was said
    Sure { chat: i64, people: Vec<i64>, history: bool, scale: f32 },
    /// Whether everybody can find a new channel
    Public(Public),
    /// Those who can only be sent a link
    Link { chat: i64, all: Vec<i64>, chosen: Vec<i64> },
}

#[derive(Clone)]
pub struct New {
    channel: bool,
    name: Entity<TextInput>,
    about: Entity<TextInput>,
    photo: Option<PathBuf>,
    span: i32,
    topics: bool,
    busy: bool,
    scale: f32,
}

#[derive(Clone)]
pub struct Adding {
    /// Zero while the group is still to be made
    chat: i64,
    new: Option<New>,
    pub find: Entity<TextInput>,
    chosen: Vec<i64>,
    /// Those that Telegram has found by the words
    found: Vec<i64>,
    busy: bool,
}

#[derive(Clone)]
pub struct Public {
    chat: i64,
    open: bool,
    name: Entity<TextInput>,
    /// What is wrong with the name, or that it is free
    said: Option<(bool, &'static str)>,
    /// The link of a private channel
    link: String,
    busy: bool,
}

/// What can be told about a public name before Telegram is asked
fn name_problem(name: &str) -> Option<&'static str> {
    if !name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
        return Some(t("lng_create_channel_link_bad_symbols"));
    }
    if name.len() < *NAME.start() {
        return Some(t("lng_create_channel_link_too_short"));
    }
    let first = name.starts_with(|ch: char| ch.is_ascii_alphabetic());
    (!first || name.len() > *NAME.end()).then(|| t("lng_create_channel_link_invalid"))
}

/// The middle square of a picture, ready to be sent
fn square(path: &Path) -> anyhow::Result<PathBuf> {
    let picture = attach::upright(std::fs::read(path)?, |w, h| {
        let scale = (640. / w.min(h).max(1) as f32).min(1.);
        ((w as f32 * scale).ceil() as u32, (h as f32 * scale).ceil() as u32)
    })?;
    let (w, h) = picture.dimensions();
    let side = w.min(h);
    anyhow::ensure!(side >= 160, "too small");
    let part = image::imageops::crop_imm(&picture, (w - side) / 2, (h - side) / 2, side, side).to_image();
    attach::store(&part, &attach::outgoing())
}

/// The link that lets people in, made if there is none yet
async fn invite_link(chat: i64, client: i32) -> Result<String, types::Error> {
    let link = if chat < CHANNELS {
        let enums::SupergroupFullInfo::SupergroupFullInfo(info) =
            functions::get_supergroup_full_info(CHANNELS - chat, client).await?;
        info.invite_link
    } else {
        let enums::BasicGroupFullInfo::BasicGroupFullInfo(info) =
            functions::get_basic_group_full_info(-chat, client).await?;
        info.invite_link
    };
    if let Some(link) = link {
        return Ok(link.invite_link);
    }
    let enums::ChatInviteLink::ChatInviteLink(made) =
        functions::create_chat_invite_link(chat, String::new(), 0, 0, false, client).await?;
    Ok(made.invite_link)
}

impl Rustgram {
    pub fn ask_making(&mut self, channel: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        let hint = t(if channel { "lng_dlg_new_channel_name" } else { "lng_dlg_new_group_name" });
        let name = self.box_field(hint, "", window, cx);
        let about = self.box_field(t("lng_create_group_description"), "", window, cx);
        let focus = name.focus_handle(cx);
        let scale = window.scale_factor();
        let new = New { channel, name, about, photo: None, span: 0, topics: false, busy: false, scale };
        self.making_show(Making::New(new), window, cx);
        window.focus(&focus, cx);
    }

    /// Whom to add to a group or channel
    pub fn ask_adding(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.load_known(chat, cx);
        self.making_people(chat, None, window, cx);
    }

    fn making_show(&mut self, page: Making, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Dialog::Contacts(Contacts::Making(page)), window, cx)
    }

    fn making_page(&mut self) -> Option<&mut Making> {
        match self.contacts_page()? {
            Contacts::Making(page) => Some(page),
            _ => None,
        }
    }

    fn making_change(&mut self, change: impl FnOnce(&mut Making), cx: &mut Context<Self>) {
        if let Some(page) = self.making_page() {
            change(page);
        }
        cx.notify();
    }

    fn making_people(&mut self, chat: i64, new: Option<New>, window: &mut Window, cx: &mut Context<Self>) {
        let find = self.people_field(t("lng_participant_filter"), cx);
        cx.subscribe_in(&find, window, |this, find, event, window, cx| match event {
            InputEvent::Changed => this.making_search(find.read(cx).text().trim().to_string(), cx),
            InputEvent::Submitted => match this.making_first(cx) {
                Some(id) => this.making_pick(id, cx),
                None if find.read(cx).text().trim().is_empty() => this.submit_contacts(window, cx),
                None => {}
            },
            _ => {}
        })
        .detach();
        let focus = find.focus_handle(cx);
        let page = Adding { chat, new, find, chosen: Vec::new(), found: Vec::new(), busy: false };
        self.making_show(Making::People(page), window, cx);
        window.focus(&focus, cx);
    }

    /// The first of those that the words in the field have found:
    /// PeerListContent::submitted
    fn making_first(&mut self, cx: &mut Context<Self>) -> Option<i64> {
        let Some(Making::People(page)) = self.making_page() else { return None };
        let page = page.clone();
        let query = page.find.read(cx).text().trim().to_string();
        if query.is_empty() { None } else { self.addable(&page, &query).first().copied() }
    }

    /// Chooses somebody, or not any more. The next one is looked for anew:
    /// peerListSetRowChecked
    fn making_pick(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(Making::People(page)) = self.making_page() else { return };
        toggle(&mut page.chosen, id);
        if page.chosen.contains(&id) {
            page.find.clone().update(cx, |find, cx| find.set("", cx));
        }
        cx.notify();
    }

    /// Asks Telegram for people whom the user does not know yet.
    fn making_search(&mut self, query: String, cx: &mut Context<Self>) {
        let client = self.client();
        if let Some(Making::People(page)) = self.making_page() {
            page.found.clear();
        }
        let Some(client) = client.filter(|_| query.chars().count() > 1) else { return };
        cx.spawn(async move |this, cx| {
            // AutoSearchTimeout
            cx.background_executor().timer(Duration::from_millis(900)).await;
            let same = |this: &mut Self, cx: &mut Context<Self>| {
                let Some(Making::People(page)) = this.making_page() else { return false };
                page.find.read(cx).text().trim() == query
            };
            if !this.update(cx, same).unwrap_or(false) {
                return;
            }
            let mut found = match functions::search_contacts(query.clone(), 50, client).await {
                Ok(Users::Users(found)) => found.user_ids,
                Err(_) => Vec::new(),
            };
            if let Ok(enums::Chats::Chats(chats)) = functions::search_public_chats(query.clone(), client).await {
                // Only a chat with a person has a number above zero.
                found.extend(chats.chat_ids.into_iter().filter(|id| *id > 0));
            }
            let _ = this.update(cx, |this, cx| {
                if same(this, cx)
                    && let Some(Making::People(page)) = this.making_page()
                {
                    page.found = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The main button of the page
    pub fn making_do(&mut self, page: Making, window: &mut Window, cx: &mut Context<Self>) {
        match page {
            Making::New(new) if new.busy => {}
            Making::New(new) => {
                if new.name.read(cx).text().trim().is_empty() {
                    return self.notify_user(t("own_enter_a_name_4").into(), cx);
                }
                match new.channel {
                    true => self.make_chat(new, Vec::new(), window, cx),
                    false => self.making_people(0, Some(new), window, cx),
                }
            }
            Making::People(page) if page.busy => {}
            Making::People(page) => match page.new {
                Some(new) => self.make_chat(new, page.chosen, window, cx),
                None if page.chosen.is_empty() => self.close_boxes(window, cx),
                // What was said before is hidden from new ones only in a small group.
                None if self.is_small(page.chat) => {
                    let (chat, people, scale) = (page.chat, page.chosen, window.scale_factor());
                    self.making_show(Making::Sure { chat, people, history: true, scale }, window, cx)
                }
                None => self.people_add(page.chat, page.chosen, true, window, cx),
            },
            Making::Sure { chat, people, history, .. } => self.people_add(chat, people, history, window, cx),
            Making::Public(page) if page.busy => {}
            Making::Public(page) => self.make_public(page, window, cx),
            Making::Link { chat, chosen, .. } => self.send_invites(chat, chosen, window, cx),
        }
    }

    /// Whether it is a basic group. In a made-up account they are all small.
    fn is_small(&self, chat: i64) -> bool {
        let group = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Group);
        group && (self.client().is_none() || chat > CHANNELS)
    }

    /// Whether the box where this name was written is still open. In both of
    /// its steps it is marked whether Telegram makes the group already.
    fn making_waits(&mut self, name: &Entity<TextInput>, busy: bool) -> bool {
        let first = self.open_box(|dialog| match dialog {
            Dialog::Contacts(Contacts::Making(Making::New(new))) if new.name == *name => Some(new),
            _ => None,
        });
        let Some(first) = first else { return false };
        first.busy = busy;
        let second = self.open_box(|dialog| match dialog {
            Dialog::Contacts(Contacts::Making(Making::People(page))) => Some(page),
            _ => None,
        });
        if let Some(second) = second {
            second.busy = busy;
        }
        true
    }

    fn make_chat(&mut self, new: New, people: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let [name, about] = [&new.name, &new.about].map(|field| field.read(cx).text().trim().to_string());
        let New { channel, topics, span, photo, name: field, .. } = new;
        let Some(client) = self.client() else {
            let id = self.chats.iter().map(|chat| chat.id).max().unwrap_or(0) + 1000;
            let mut chat = model::Chat::new(id, if channel { ChatKind::Channel } else { ChatKind::Group }, name);
            chat.status = crate::telegram::td::members(people.len() as i32 + 1, channel);
            (chat.manages, chat.power, chat.forum) = (true, Power::ALL, topics);
            (chat.joined, chat.loaded, chat.complete, chat.photo) = (true, true, true, photo);
            chat.place(model::ALL, model::now(), false);
            self.chats.push(chat);
            return self.made_chat(id, channel, people, Vec::new(), window, cx);
        };
        self.making_waits(&field, true);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let work = async {
                let (id, failed) = if !channel && !topics {
                    let CreatedBasicGroupChat::CreatedBasicGroupChat(made) =
                        functions::create_new_basic_group_chat(people, name, span, client).await?;
                    let failed = made.failed_to_add_members.failed_to_add_members;
                    (made.chat_id, failed.into_iter().map(|failed| failed.user_id).collect())
                } else {
                    let made = functions::create_new_supergroup_chat(
                        name, topics, channel, about, None, span, false, client,
                    );
                    let enums::Chat::Chat(chat) = made.await?;
                    // The group is there even if nobody could be added.
                    let everyone = people.clone();
                    (chat.id, add_people(chat.id, people, 0, client).await.unwrap_or(everyone))
                };
                if let Some(photo) = photo {
                    let photo = InputFile::Local(types::InputFileLocal { path: photo.display().to_string() });
                    let photo = InputChatPhoto::Static(types::InputChatPhotoStatic { photo });
                    if let Err(error) = functions::set_chat_photo(id, Some(photo), client).await {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                    }
                }
                Ok::<_, types::Error>((id, failed))
            };
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                // Without its box it only comes into the list of chats.
                Ok(_) if !this.making_waits(&field, true) => {}
                Ok((id, failed)) => this.made_chat(id, channel, Vec::new(), failed, window, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.making_waits(&field, false);
                    let what = if channel { t("lng_channel_badge") } else { t("own_the_group") };
                    this.notify_user(say("own_could_not_create", &[("what", &what), ("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    /// `added` are put into a made-up group by hand.
    fn made_chat(
        &mut self,
        id: i64,
        channel: bool,
        added: Vec<i64>,
        failed: Vec<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_boxes(window, cx);
        self.open(id, window, cx);
        self.load_known(id, cx);
        self.demo_members(id, added);
        if channel {
            let name = self.box_field("link", "", window, cx);
            cx.subscribe(&name, |this, name, event, cx| {
                if matches!(event, InputEvent::Changed) {
                    this.check_public(name.read(cx).text().trim().to_string(), cx);
                }
            })
            .detach();
            let page = Public { chat: id, open: true, name: name.clone(), said: None, link: String::new(), busy: false };
            self.making_show(Making::Public(page), window, cx);
            window.focus(&name.focus_handle(cx), cx);
            self.load_public_link(id, cx);
        } else {
            self.offer_link(id, failed, window, cx);
        }
    }

    fn demo_members(&mut self, chat: i64, people: Vec<i64>) {
        if self.client().is_none()
            && let Some(known) = self.known.get_mut(&chat)
        {
            let member = |id| (id, ChatMemberStatus::Member(Default::default()));
            known.statuses.extend(people.into_iter().map(member));
        }
        self.show_members(chat);
    }

    fn load_public_link(&mut self, chat: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            if let Some(Making::Public(page)) = self.making_page() {
                page.link = "https://t.me/+example".into();
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(link) = invite_link(chat, client).await else { return };
            let _ = this.update(cx, |this, cx| match this.making_page() {
                Some(Making::Public(page)) if page.chat == chat => {
                    page.link = link;
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    /// Whether a new channel can have such a public name
    fn check_public(&mut self, name: String, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(Making::Public(page)) = self.making_page() else { return };
        let (chat, problem) = (page.chat, name_problem(&name));
        page.said = match problem {
            _ if name.is_empty() => None,
            Some(problem) => Some((false, problem)),
            None => Some((true, t("lng_create_channel_link_pending"))),
        };
        cx.notify();
        if name.is_empty() || problem.is_some() {
            return;
        }
        let Some(client) = client else {
            page.said = Some((true, t("lng_create_channel_link_available")));
            return;
        };
        cx.spawn(async move |this, cx| {
            // UsernameCheckTimeout
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let current = |this: &mut Self, cx: &mut Context<Self>| {
                let Some(Making::Public(page)) = this.making_page() else { return false };
                page.name.read(cx).text().trim() == name
            };
            if !this.update(cx, current).unwrap_or(false) {
                return;
            }
            let said = match functions::check_chat_username(chat, name.clone(), client).await {
                Ok(CheckChatUsernameResult::Ok) => (true, t("lng_create_channel_link_available")),
                Ok(CheckChatUsernameResult::PublicChatsTooMany | CheckChatUsernameResult::PublicGroupsUnavailable) => {
                    (false, t("own_you_already_have_too"))
                }
                Ok(CheckChatUsernameResult::UsernameInvalid) => (false, t("lng_create_channel_link_invalid")),
                _ => (false, t("lng_create_channel_link_occupied")),
            };
            let _ = this.update(cx, |this, cx| {
                if current(this, cx)
                    && let Some(Making::Public(page)) = this.making_page()
                {
                    page.said = Some(said);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn make_public(&mut self, page: Public, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, name) = (page.chat, page.name.read(cx).text().trim().to_string());
        // Whom to add is asked once the box is closed: `making_closed`.
        if !page.open {
            return self.close_dialog(window, cx);
        }
        if let Some(problem) = name_problem(&name) {
            return self.making_change(
                |page| {
                    if let Making::Public(page) = page {
                        page.said = Some((false, problem));
                    }
                },
                cx,
            );
        }
        let Some(client) = self.client() else {
            self.demo_links.insert(chat, name);
            return self.close_dialog(window, cx);
        };
        let waits = move |this: &mut Self, busy: bool| match this.making_page() {
            Some(Making::Public(page)) if page.chat == chat => {
                page.busy = busy;
                true
            }
            _ => false,
        };
        waits(self, true);
        cx.spawn_in(window, async move |this, cx| {
            let done = functions::set_supergroup_username(CHANNELS - chat, name, client).await;
            let _ = this.update_in(cx, |this, window, cx| match done {
                Ok(_) if waits(this, true) => this.close_dialog(window, cx),
                Ok(_) => {}
                Err(error) => {
                    waits(this, false);
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_could_not_save_the_link", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    /// However the box about the link of a new channel is closed, it is asked
    /// next whom to add: SetupChannelBox::prepare.
    pub fn making_closed(&mut self, page: &Making, window: &mut Window, cx: &mut Context<Self>) {
        if let Making::Public(page) = page {
            self.ask_adding(page.chat, window, cx);
        }
    }

    /// Adds people. `history` shows them the last messages of a small group.
    pub fn people_add(
        &mut self,
        chat: i64,
        people: Vec<i64>,
        history: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_boxes(window, cx);
        let Some(client) = self.client() else {
            // One of the example does not let himself be added.
            let (failed, people): (Vec<_>, Vec<_>) = people.into_iter().partition(|id| *id == 13);
            if !people.is_empty() {
                self.demo_members(chat, people);
                self.notify_user(t("own_the_members_are_added").into(), cx);
            }
            return self.offer_link(chat, failed, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let count = people.len();
            let done = add_people(chat, people, if history { 100 } else { 0 }, client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(failed) => {
                        if failed.len() < count {
                            this.notify_user(t("own_the_members_are_added").into(), cx);
                        }
                        this.offer_link(chat, failed, window, cx);
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(say("own_could_not_add", &[("message", &error.message)]), cx);
                    }
                }
                this.load_known(chat, cx);
            });
        })
        .detach();
    }

    /// Offers a link for those who do not let themselves be added.
    pub fn offer_link(&mut self, chat: i64, failed: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        if !failed.is_empty() {
            let page = Making::Link { chat, all: failed.clone(), chosen: failed };
            self.making_show(page, window, cx);
        }
    }

    fn send_invites(&mut self, chat: i64, people: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        // Enter comes here without the button too.
        if people.is_empty() || !self.chat(chat).is_some_and(|chat| chat.power.invite) {
            return;
        }
        self.close_boxes(window, cx);
        let done = match people.as_slice() {
            [one] => tf("lng_via_link_shared_one", &[("user", &self.chat_name(*one))]),
            all => tn("lng_via_link_shared_many", all.len() as i64, &[]),
        };
        let done = done.replace("**", "");
        let Some(client) = self.client() else { return self.notify_user(done, cx) };
        let public = Some(self.public_link(chat)).filter(|name| !name.is_empty());
        cx.spawn(async move |this, cx| {
            let work = async {
                let link = match public {
                    Some(name) => format!("https://t.me/{name}"),
                    None => invite_link(chat, client).await?,
                };
                let send = async |user| {
                    let enums::Chat::Chat(to) = functions::create_private_chat(user, false, client).await?;
                    let content = InputMessageContent::InputMessageText(types::InputMessageText {
                        text: types::FormattedText { text: link.clone(), entities: Vec::new() },
                        link_preview_options: None,
                        clear_draft: false,
                    });
                    functions::send_message(to.id, None, None, None, content, client).await
                };
                // One who cannot be written to does not keep it from the rest.
                let mut result = Ok(());
                for user in people {
                    if let Err(error) = send(user).await {
                        result = Err(error);
                    }
                }
                result
            };
            let result = work.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.notify_user(done, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_could_not_send_the_link", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    fn making_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("own_choose_a_photo").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let ready = cx.background_executor().spawn(async move { square(&path) }).await;
            let _ = this.update(cx, |this, cx| match ready {
                Ok(path) => this.making_change(
                    |page| {
                        if let Making::New(new) = page {
                            new.photo = Some(path);
                        }
                    },
                    cx,
                ),
                Err(error) => {
                    eprintln!("chat picture: {error:#}");
                    this.notify_user(t("own_a_jpg_png_or").into(), cx);
                }
            });
        })
        .detach();
    }

    // How it looks

    pub fn making_box(&self, page: &Making, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        match page {
            Making::New(new) => {
                let title = if new.channel { "lng_create_channel_title" } else { "lng_create_group_title" };
                let action = if new.channel { "lng_create_group_create" } else { "lng_create_group_next" };
                (t(title), self.making_new(new, cx), t(action))
            }
            Making::People(page) => {
                let channel = self.chat(page.chat).is_some_and(|chat| chat.kind == ChatKind::Channel);
                let title = if channel { "lng_channel_add_members" } else { "lng_profile_add_participant" };
                let action = match (&page.new, page.chosen.is_empty()) {
                    (Some(_), _) => t("lng_create_group_create"),
                    (None, true) => "",
                    (None, false) => t("lng_participant_invite"),
                };
                (t(title), self.making_list(page, cx), action)
            }
            Making::Sure { chat, people, history, scale } => {
                let group = self.chat_name(*chat);
                let words = match people.as_slice() {
                    [one] => {
                        let user = self.chat_name(*one);
                        tf("lng_participant_invite_sure", &[("user", &user), ("group", &group)])
                    }
                    all => tn("lng_participant_invite_sure_many", all.len() as i64, &[("group", &group)]),
                };
                let past = checkbox("history", t("lng_participant_invite_history").into(), *history, *scale);
                let past = past.on_click(cx.listener(|this, _, _, cx| {
                    this.making_change(
                        |page| {
                            if let Making::Sure { history, .. } = page {
                                *history = !*history;
                            }
                        },
                        cx,
                    )
                }));
                let body = div().child(label(&words.replace("**", ""))).child(div().mt(px(20.)).child(past));
                ("", body, t("lng_participant_invite"))
            }
            Making::Public(page) => {
                (t("lng_create_channel_title"), self.making_public(page, cx), t("lng_create_group_next"))
            }
            Making::Link { chat, all, chosen } => self.making_link(*chat, all, chosen, cx),
        }
    }

    fn making_new(&self, new: &New, cx: &mut Context<Self>) -> Div {
        // defaultUserpicButton: the photo with the camera on it
        let photo = div()
            .id("new-photo")
            .flex_none()
            .size(px(76.))
            .rounded_full()
            .overflow_hidden()
            .bg(c("activeButtonBg"))
            .hover(|s| s.bg(c("activeButtonBgOver")))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .map(|el| match &new.photo {
                Some(path) => el.child(img(path.clone()).size_full().object_fit(ObjectFit::Cover)),
                None => el.child(icon("settings_photo", c("activeButtonFg"), new.scale)),
            })
            .on_click(cx.listener(|this, _, window, cx| this.making_photo(window, cx)));
        let top = div()
            .flex()
            .items_center()
            .gap(px(20.))
            .mb(px(16.))
            .child(photo)
            .child(div().flex_1().min_w_0().child(contacts_field(&new.name)));
        if new.channel {
            return div().child(top).child(contacts_field(&new.about));
        }
        let spans = SPANS.map(|(span, words)| {
            let on = span == new.span;
            div()
                .id(words)
                .px(px(12.))
                .py(px(5.))
                .rounded(px(14.))
                .cursor_pointer()
                .map(|el| match on {
                    true => el.bg(c("activeButtonBg")).text_color(c("activeButtonFg")),
                    false => el.bg(c("windowBgOver")).hover(|s| s.bg(c("windowBgRipple"))),
                })
                .child(t(words))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.making_change(
                        |page| {
                            if let Making::New(new) = page {
                                new.span = span;
                            }
                        },
                        cx,
                    )
                }))
        });
        let topics = checkbox("new-topics", t("own_with_topics").into(), new.topics, new.scale);
        div()
            .child(top)
            .child(div().mb(px(8.)).child(t("lng_manage_messages_ttl_title")))
            .child(div().flex().flex_wrap().gap(px(6.)).children(spans))
            .child(div().mt(px(8.)).mb(px(18.)).text_color(c("windowSubTextFg")).child(t("own_create_group_ttl_about")))
            .child(topics.on_click(cx.listener(|this, _, _, cx| {
                this.making_change(
                    |page| {
                        if let Making::New(new) = page {
                            new.topics = !new.topics;
                        }
                    },
                    cx,
                )
            })))
    }

    /// Those who can be added: the contacts, those with a chat, and what
    /// Telegram has found
    fn addable(&self, page: &Adding, query: &str) -> Vec<i64> {
        let query = query.to_lowercase();
        let name = query.trim_start_matches('@');
        let statuses = self.known.get(&page.chat).map(|known| &known.statuses);
        let inside = |id: &i64| statuses.and_then(|all| all.get(id)).is_some_and(is_member);
        let talks: std::collections::HashSet<i64> =
            self.chats.iter().filter(|chat| !chat.lists.is_empty()).map(|chat| chat.peer).collect();
        let fits = |person: &crate::people::profile::Person| {
            person.name.to_lowercase().contains(&query)
                || !name.is_empty() && person.username.to_lowercase().starts_with(name)
        };
        let mut found: Vec<(bool, String, i64)> = self
            .people
            .iter()
            .filter(|(id, person)| person.contact || talks.contains(id))
            .filter(|(id, person)| **id != self.me && !SERVICE.contains(id) && !inside(id) && fits(person))
            .map(|(id, person)| (!person.contact, person.name.to_lowercase(), *id))
            .collect();
        found.sort();
        let mut found: Vec<i64> = found.into_iter().map(|(_, _, id)| id).collect();
        let more = page.found.iter().filter(|id| **id != self.me && !inside(id) && self.people.contains_key(id));
        for id in more {
            if !found.contains(id) {
                found.push(*id);
            }
        }
        found
    }

    fn making_list(&self, page: &Adding, cx: &mut Context<Self>) -> Div {
        let found = self.addable(page, page.find.read(cx).text().trim());
        let empty = found.is_empty();
        let rows: Vec<Stateful<Div>> = found
            .into_iter()
            .map(|id| {
                self.contact_row(id, page.chosen.contains(&id))
                    .on_click(cx.listener(move |this, _, _, cx| this.making_pick(id, cx)))
            })
            .collect();
        let rows = div()
            .id("adding")
            .mx(px(-24.))
            .h(px(360.))
            .overflow_y_scroll()
            .when(empty, |el| {
                el.child(div().px(px(24.)).text_color(c("windowSubTextFg")).child(t("lng_blocked_list_not_found")))
            })
            .children(rows);
        let count = match page.chosen.len() {
            0 => String::new(),
            count => say("own_chosen", &[("count", &count)]),
        };
        let count = div().flex_none().text_color(c("windowSubTextFg")).child(count);
        div()
            .child(contacts_field(&page.find).flex().child(div().flex_1()).child(count))
            .child(crate::kit::scroll::scrolled("adding-scroll", rows, |bar| bar.solid().edges()))
    }

    fn making_public(&self, page: &Public, cx: &mut Context<Self>) -> Div {
        let choice = |open: bool, title: &'static str, about: &'static str| {
            div()
                .id(title)
                .flex()
                .gap(px(12.))
                .mb(px(16.))
                .cursor_pointer()
                .child(crate::kit::toggles::radio(("open", usize::from(open)), page.open == open))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(t(title))
                        .child(div().mt(px(3.)).text_color(c("windowSubTextFg")).child(t(about))),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.making_change(
                        |page| {
                            if let Making::Public(page) = page {
                                page.open = open;
                            }
                        },
                        cx,
                    )
                }))
        };
        let grey = |words: &'static str| div().text_color(c("windowSubTextFg")).child(words);
        let link = page.link.clone();
        let link_row = div()
            .id("new-link")
            .py(px(8.))
            .truncate()
            .text_color(c("windowActiveTextFg"))
            .cursor_pointer()
            .child(link.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                crate::app::hidden::copy(cx, ClipboardItem::new_string(link.clone()));
                this.notify_user(t("lng_create_channel_link_copied").into(), cx);
            }));
        let below = match page.open {
            true => {
                let said = page.said.map(|(fine, words)| {
                    div().text_color(c(if fine { "boxTextFgGood" } else { "boxTextFgError" })).child(words)
                });
                div()
                    .child(
                        contacts_field(&page.name).flex().flex_row_reverse().justify_end().child(grey("t.me/")),
                    )
                    .child(div().h(px(22.)).children(said))
                    .child(grey(t("lng_create_channel_link_about")))
            }
            false => div().child(t("lng_create_group_invite_link")).child(link_row),
        };
        div()
            .child(choice(true, "lng_create_public_channel_title", "lng_create_public_channel_about"))
            .child(choice(false, "lng_create_private_channel_title", "lng_create_private_channel_about"))
            .child(below)
    }

    fn making_link(
        &self,
        chat: i64,
        all: &[i64],
        chosen: &[i64],
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str) {
        let found = self.chat(chat);
        let can = found.is_some_and(|chat| chat.power.invite);
        let channel = found.is_some_and(|chat| chat.kind == ChatKind::Channel);
        let words = match all {
            [one] => {
                let name = self.chat_name(*one);
                let user = [("user", name.as_str())];
                match (can, channel) {
                    (false, _) => tf("lng_via_link_cant_one", &user),
                    (_, true) => tf("lng_via_link_channel_one", &user),
                    _ => tf("lng_via_link_group_one", &user),
                }
            }
            all => {
                let key = match (can, channel) {
                    (false, _) => "lng_via_link_cant_many",
                    (_, true) => "lng_via_link_channel_many",
                    _ => "lng_via_link_group_many",
                };
                tn(key, all.len() as i64, &[])
            }
        };
        let rows: Vec<_> = all
            .iter()
            .map(|&id| {
                self.contact_row(id, can && chosen.contains(&id)).on_click(cx.listener(move |this, _, _, cx| {
                    this.making_change(
                        |page| {
                            if let Making::Link { chosen, .. } = page {
                                toggle(chosen, id);
                            }
                        },
                        cx,
                    )
                }))
            })
            .collect();
        let rows = div().id("only-link").mx(px(-24.)).mt(px(12.)).max_h(px(300.)).overflow_y_scroll().children(rows);
        let rows = crate::kit::scroll::scrolled("only-link-scroll", rows, |bar| bar.solid().edges());
        let title = if can { "lng_via_link_send" } else { "lng_via_link_cant" };
        let action = if can && !chosen.is_empty() { t("lng_via_link_send") } else { "" };
        (t(title), div().child(label(&words.replace("**", ""))).child(rows), action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_names_are_looked_at_before_asking() {
        assert_eq!(name_problem("rust_news"), None);
        for name in ["", "abcd", "1news", "news!", "новости", &"a".repeat(33)] {
            assert!(name_problem(name).is_some(), "{name}");
        }
    }
}
