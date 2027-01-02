//! Small boxes over the window: confirmations, a new contact, a QR code.

use crate::kit::lang::{say, t};
use crate::{
    app::keys::{Keys, typing},
    kit::anim,
    messages::batch,
    kit::emoji,
    kit::field::{field, search},
    chats::folders::Page,
    messages::forward::Parcel,
    kit::input::{InputEvent, TextInput},
    calls::link_call::Step,
    app::login::qr,
    telegram::model::ChatKind,
    kit::theme::c,
    chats::secret::Ask,
    stickers::ask::{Ask as About, Change},
    ui::{Rustgram, key_stop, step_focus},
};
use gpui::{
    AnyElement, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    SharedString, Stateful, Window, div, prelude::*, px,
};
use std::time::Instant;

#[derive(Clone)]
pub enum Dialog {
    Delete {
        chat: i64,
        messages: Vec<i64>,
        /// Delete for everyone, and whether that can be chosen
        revoke: bool,
        choice: bool,
    },
    Block { user: i64 },
    /// Deleting the messages of a chat, and with `remove` the chat itself
    Erase { chat: i64, remove: bool, revoke: bool, choice: bool },
    Leave { chat: i64 },
    Calls(crate::calls::call_log::Log),
    /// What the middle button and a swipe do with a chat of the list
    QuickAction,
    /// Channels that can stand in the profile, once they are known
    OwnChannel(Option<Vec<i64>>),
    /// The sets whose stickers are on a photo
    AttachedSets(Vec<crate::media::viewer_more::Attached>),
    /// Choosing people or a chat for a bot
    Hand(crate::bots::asks::Hand),
    /// Choosing the emoji after the user's name
    Status(crate::stickers::status::Statuses),
    /// Saving a chat or the whole account to the disk
    Export,
    /// A photo of a profile from the camera, and one of an emoji
    FaceCamera,
    FaceMaker,
    /// The short profile of somebody
    Card,
    /// Ending the call of a group for everybody
    EndRoom { chat: i64, room: i32 },
    LinkCall(Step),
    Contact { user: i64, first: Entity<TextInput>, last: Entity<TextInput>, share: bool },
    RemoveContact { user: i64 },
    /// Leaving the program would break off what these words tell of. Whether
    /// it starts anew after that
    Quit(crate::app::tray::Breaks, bool),
    /// What has broken off the last run
    Crashed(String),
    /// Making a link of a part of a text field
    Link {
        field: Entity<TextInput>,
        part: std::ops::Range<usize>,
        text: Entity<TextInput>,
        url: Entity<TextInput>,
    },
    /// The language of a block of code
    Code {
        field: Entity<TextInput>,
        part: std::ops::Range<usize>,
        language: Entity<TextInput>,
    },
    /// Choosing the chats to forward messages to
    Forward { parcel: Parcel, find: Entity<TextInput>, to: Vec<i64> },
    /// Over it: the topic of a group that gets them
    Topic { chat: i64, find: Entity<TextInput> },
    /// `more` tells the members of a group, or pins for the other person too.
    Pin { chat: i64, message: i64, more: bool },
    Unpin { chat: i64, message: i64 },
    /// When to send a message
    When(crate::messages::later::When),
    /// Messages that wait for their time
    Later { chat: i64 },
    /// Who has read a message, and when
    Seen { people: Vec<(i64, i64)> },
    /// Whose messages to look for in the open chat
    Sender { people: Vec<(i64, String)> },
    /// The calendar for going to a day: the month shown and the day marked
    /// With `pick` days are chosen for deleting: none, one, or the first and last
    Dates { year: i64, month: u32, day: i64, pick: Option<Vec<i64>> },
    Poll(crate::messages::polls::Making),
    /// A group or channel
    Manage(crate::groups::manage::Manage),
    Sure(crate::groups::manage::Sure),
    Secret(crate::chats::secret::Ask),
    StopPoll { chat: i64, message: i64 },
    /// Choosing the chat to send a contact to
    Pick { user: i64 },
    /// A text from a link, and the chat for it is to be chosen
    SendText(crate::telegram::written::Written),
    /// The same with the files that Explorer has given
    SendFiles(Vec<std::path::PathBuf>),
    Share { user: i64, to: i64 },
    Qr(String),
    /// Whether to open an address in the browser
    Open(String),
    /// What a bot wants to say
    Alert(String),
    /// Whether to send the user's phone number
    Phone { bot: i64 },
    Folder(crate::chats::folders::Editing),
    /// A folder, and the chats that can be left with it
    DeleteFolder { id: i32, left: crate::chats::shared::Picked },
    /// A story that is about to be published
    Story(crate::stories::post::Post),
    /// The chat and the number of a story
    DeleteStory((i64, i32)),
    /// Pictures that become stickers
    NewStickers(crate::stickers::sticker_maker::Maker),
    /// A new task for a checklist
    Task { chat: i64, message: i64, field: Entity<TextInput> },
    Translation(crate::messages::translate::Translation),
    /// Who voted or reacted
    Crowd(crate::messages::about::Crowd),
    Report(crate::messages::about::Report),
    AboutAds(crate::ads::About),
    Proxies(crate::settings::proxies::Proxies),
    Contacts(crate::people::contacts::Contacts),
    /// The parts of «Избранное»
    Saved,
    Tune(crate::settings::tunes::Whose),
    /// Recent actions in a group
    Journal(crate::groups::journal::Journal),
    /// Numbers and charts about a channel or a post
    Stats(crate::groups::stats::Stats),
    /// Links of a folder, and somebody else's folder
    FolderLinks(crate::chats::folder_links::Links),
    FolderInvite(crate::chats::folder_links::Invite),
    /// In whose name to write
    Speaker { chat: i64 },
    /// After how long something ends by itself
    Idle(crate::settings::window::Idle),
    /// Who has written to a channel of the user
    Talks { chat: i64 },
    Rate(crate::messages::taps::Rating),
    Login(crate::messages::quick::Login),

    /// The picture of a contact
    Face { user: i64 },
    /// The usernames of the user
    Names,
    OfferBirthday { user: i64, date: Entity<TextInput> },
    /// A new title for a sticker set of the user
    SetName { name: String, field: Entity<TextInput> },
    /// The caption of a GIF from the panel
    Gif { gif: crate::telegram::model::Media, field: Entity<TextInput> },
    /// The name of a story album, zero for a new one that gets `story`
    Album { id: i32, story: Option<i32>, field: Entity<TextInput> },
    /// The theme of a chat
    Look { chat: i64 },
    /// Telegram has something to say
    Notice(String),
    /// Windows decides whether it is night, and the user wants another theme
    /// (or, with none, the other time of day): the main button ends that.
    AutoNight(Option<crate::kit::theme::Theme>),
    /// What a theme from a file looks like, and whether to keep it once it is on
    ThemeFile(crate::settings::window::ThemeFile),
    ThemeKeep(crate::settings::window::ThemeKeep),
    /// An accent colour of the user's own for the theme that is on
    Accent(crate::kit::theme::editor::Editor),
    /// The family that everything is written in
    Font(crate::kit::theme::font::Fonts),
    /// The wallpapers of Telegram, and one that is tried on before it is taken
    Wallpaper(crate::settings::window::Wallpapers),
    /// The guards of the account: a ban, the terms, a lost password, its end
    Safety(Box<crate::app::safety::Safety>),
    /// Signing out of a site, or of all with zero
    LeaveSite { id: i64, name: String },
    /// Whether to connect through the proxy of a link
    UseProxy(crate::settings::proxy_ways::Offer),
    /// Whether to take the language of a link, English or Russian
    Language(crate::settings::window::interface::Tongue),
    /// The program has to start anew for a language: lng_sure_save_language
    Restart(crate::settings::window::interface::Switch),
    /// The set of a sticker
    Stickers(crate::stickers::set_box::Set),
    /// The microphone and the speakers
    Devices,
    ShowScreen,
    /// Ending a session, or all others
    EndSession { id: Option<i64> },
    LogOut,
    ClearStorage,
    /// Bringing back the usual notifications everywhere
    ResetNotifications,
    /// Changing the picture, the phone number or the password
    Form(crate::settings::account::Form),
    /// Exceptions of a privacy setting
    Except(crate::settings::account::Except),
    /// The countries, with the field that looks for one
    Country(Entity<TextInput>),
    /// Whether to open a mini app
    App(crate::bots::webapp::Launch),
    Pay(Box<crate::bots::pay::Bill>),
    /// A question of the pages about the company
    Business(Box<crate::business::Ask>),
    /// Choosing the folder to put a chat into
    ToFolder { chat: i64 },
    /// Whether all key combinations become the usual ones again
    ResetKeys,
    /// Whether what was changed in a message is thrown away
    CancelEdit,
    /// Whether what is recorded is thrown away
    Discard(crate::media::record_bar::Discard),
}

/// What the window keeps about its boxes beside the open one, which is
/// `Rustgram::dialog`: LayerStackWidget.
#[derive(Default)]
pub struct Boxes {
    /// The boxes that the open one lies over, the lowest first, each with
    /// what had the focus in it. They are not drawn: pushLayer hides the
    /// layer that another one covers.
    under: Vec<(Dialog, Option<FocusHandle>)>,
    /// The box that is fading away
    gone: anim::Ghost<Dialog>,
}

impl Boxes {
    /// What makes two boxes the same one. The steps of a new group, what the
    /// list of contacts asks, what is asked about a bot, about stars or about the
    /// company, and who may see a story lie over one another.
    fn kind(dialog: &Dialog) -> impl PartialEq + use<> {
        let step = match dialog {
            Dialog::Contacts(contacts) => Some(contacts.step()),
            _ => None,
        };
        let goal = match dialog {
            Dialog::Hand(hand) => Some(std::mem::discriminant(&hand.goal)),
            _ => None,
        };
        let story = match dialog {
            Dialog::Story(post) => Some(std::mem::discriminant(&post.task)),
            _ => None,
        };
        let page = match dialog {
            Dialog::Pay(bill) => Some(bill.kind()),
            _ => None,
        };
        let business = match dialog {
            Dialog::Business(ask) => Some(std::mem::discriminant(&**ask)),
            _ => None,
        };
        (std::mem::discriminant(dialog), step, goal, story, page, business)
    }

    /// showBox with LayerOption::KeepOther: `new` lies over the open box,
    /// which keeps `focus` for its return. A box of a kind that is in the
    /// stack already is the next step of that box: it takes its place, and
    /// what lay over it is closed.
    fn put(&mut self, top: &mut Option<Dialog>, new: Dialog, focus: Option<FocusHandle>) {
        match top.take() {
            Some(open) => self.under.push((open, focus)),
            // Without an open box nothing is under it.
            None => self.under.clear(),
        }
        let kind = Self::kind(&new);
        if let Some(at) = self.under.iter().position(|(other, _)| Self::kind(other) == kind) {
            self.under.truncate(at);
        }
        *top = Some(new);
    }

    /// closeLayer: the open box is closed, and the one under it is open
    /// again. Returns the closed box and what had the focus in the other.
    fn close(&mut self, top: &mut Option<Dialog>) -> (Option<Dialog>, Option<FocusHandle>) {
        let (under, focus) = self.under.pop().unzip();
        (std::mem::replace(top, under), focus.flatten())
    }

    /// clearLayers: no box is left.
    fn clear(&mut self, top: &mut Option<Dialog>) {
        self.under.clear();
        *top = None;
    }

    /// A box that is open, the top one or one that lies under it.
    fn find<'a, T>(
        &'a mut self,
        top: &'a mut Option<Dialog>,
        pick: impl Fn(&mut Dialog) -> Option<&mut T>,
    ) -> Option<&'a mut T> {
        top.iter_mut().chain(self.under.iter_mut().rev().map(|(dialog, _)| dialog)).find_map(pick)
    }
}

/// defaultBoxButton, and attentionBoxButton for what cannot be taken back:
/// as wide as its text and 30, 34 high, the radius of buttonRadius.
pub fn button(id: &'static str, label: impl Into<SharedString>, color: &str) -> Stateful<Div> {
    let (over, bg, ripple) = match color {
        "attentionButtonFg" => ("attentionButtonFgOver", "attentionButtonBgOver", "attentionButtonBgRipple"),
        "lightButtonFg" => ("lightButtonFgOver", "lightButtonBgOver", "lightButtonBgRipple"),
        // A button that cannot be pressed yet keeps its colour.
        _ => (color, "lightButtonBgOver", "lightButtonBgRipple"),
    };
    let button = div()
        .id(id)
        .relative()
        .h(px(34.))
        .px(px(15.))
        .rounded(px(4.))
        .flex()
        .items_center()
        .cursor_pointer()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(color))
        .hover(|s| s.bg(c(bg)).text_color(c(over)))
        .child(anim::ripple_of("ripple", anim::Shape::Rounded(4.), ripple))
        .child(label.into());
    key_stop(button, bg)
}

/// The title of a box: boxTitleHeight
pub fn heading(title: &'static str) -> Div {
    div()
        .flex_none()
        .h(px(48.))
        .pl(px(24.))
        .pt(px(13.))
        .text_size(px(16.))
        .line_height(px(22.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("boxTitleFg"))
        .child(title)
}

/// buttonPadding of defaultBox: 6 between the buttons, 10 around them
pub fn buttons() -> Div {
    div().flex_none().flex().justify_end().gap(px(6.)).p(px(10.))
}

/// boxLabel: the text of a box, 14 in lines of 22.
pub fn label(text: &str) -> Div {
    div().text_size(px(14.)).line_height(px(22.)).child(emoji::text(text))
}

/// The same for words of a language with bold ones among them
pub fn label_rich(text: &str) -> Div {
    div().text_size(px(14.)).line_height(px(22.)).child(emoji::rich(text))
}

/// defaultBoxCheckbox: the square of 22, and the text of a box 12 from it and
/// 1 lower. A press on the square spreads a ripple in a circle that is 8
/// wider on every side.
pub fn checkbox(id: &'static str, label: String, checked: bool, scale: f32) -> Stateful<Div> {
    checkbox_of(id, emoji::text(&label), checked, scale)
}

/// The same with words that are more than words
pub fn checkbox_of(id: &'static str, label: impl IntoElement, checked: bool, scale: f32) -> Stateful<Div> {
    // rippleBg and rippleBgActive
    let wave = if checked { "lightButtonBgOver" } else { "windowBgOver" };
    let square = div()
        .relative()
        .flex_none()
        .size(px(22.))
        .child(div().absolute().left(px(-8.)).top(px(-8.)).size(px(38.)).child(anim::ripple_of("ripple", anim::Shape::Circle(19.), wave)))
        .child(crate::kit::toggles::check(checked, scale));
    // boxMediumSkip under the text of the box
    let row = div().id(id).mt(px(20.)).rounded(px(4.)).flex().items_start().gap(px(12.)).cursor_pointer();
    key_stop(row, "windowBgOver")
        .child(square)
        .child(div().min_w_0().pt(px(1.)).text_size(px(14.)).line_height(px(20.)).child(label))
}

impl Rustgram {
    pub fn ask(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) {
        // What members have written is deleted together with what to do about them.
        if let Dialog::Delete { chat, messages, .. } = &dialog
            && self.manage_moderates(*chat, messages, window, cx)
        {
            return;
        }
        self.menu = None;
        self.profile_menu = None;
        self.chat_menu = None;
        self.folder_menu = None;
        // Another box has another list for the arrows.
        cx.global_mut::<Keys>().picker = Default::default();
        // What has the focus in the open box gets it back with the box.
        let focus = window.focused(cx).filter(|_| self.dialog_focus.contains_focused(window, cx));
        self.box_focus(&dialog, window, cx);
        self.boxes.put(&mut self.dialog, dialog, focus);
        cx.notify();
    }

    /// Which box is on top, to see whether it is still the same when an
    /// answer comes
    pub fn box_on_top(&self) -> Option<(std::mem::Discriminant<Dialog>, u64)> {
        let serial = |dialog: &Dialog| if let Dialog::Pay(bill) = dialog { bill.serial } else { 0 };
        self.dialog.as_ref().map(|dialog| (std::mem::discriminant(dialog), serial(dialog)))
    }

    /// A box that is open, the top one or one that another lies over: what
    /// comes for a box reaches it there too.
    pub fn open_box<T>(&mut self, pick: impl Fn(&mut Dialog) -> Option<&mut T>) -> Option<&mut T> {
        self.boxes.find(&mut self.dialog, pick)
    }

    /// The focus goes into a box that is shown: to its first field, or to
    /// the box itself.
    fn box_focus(&self, dialog: &Dialog, window: &mut Window, cx: &mut Context<Self>) {
        match dialog {
            Dialog::Link { text, url, .. } => {
                let empty = text.read(cx).text().is_empty();
                window.focus(&if empty { text } else { url }.focus_handle(cx), cx)
            }
            Dialog::OfferBirthday { date, .. } => window.focus(&date.focus_handle(cx), cx),
            Dialog::Task { field, .. }
            | Dialog::Album { field, .. }
            | Dialog::Gif { field, .. }
            | Dialog::SetName { field, .. } => window.focus(&field.focus_handle(cx), cx),
            Dialog::Status(statuses) => window.focus(&statuses.find.focus_handle(cx), cx),
            Dialog::Code { language, .. } => window.focus(&language.focus_handle(cx), cx),
            Dialog::Accent(editor) => window.focus(&editor.first().focus_handle(cx), cx),
            Dialog::Font(fonts) => window.focus(&fonts.find().focus_handle(cx), cx),
            Dialog::Contact { first, .. } => window.focus(&first.focus_handle(cx), cx),
            Dialog::NewStickers(maker) => window.focus(&maker.title.focus_handle(cx), cx),
            Dialog::Story(post) => {
                let field = post.is_typed().then(|| post.caption.focus_handle(cx));
                window.focus(&field.unwrap_or(self.dialog_focus.clone()), cx)
            }
            Dialog::Manage(manage) => window.focus(&manage.first.focus_handle(cx), cx),
            Dialog::When(when) => window.focus(&when.time.focus_handle(cx), cx),
            Dialog::Poll(making) => window.focus(&making.question.focus_handle(cx), cx),
            Dialog::Folder(editing) => window.focus(&editing.name.focus_handle(cx), cx),
            Dialog::Except(except) => window.focus(&except.find.focus_handle(cx), cx),
            Dialog::Country(find) => window.focus(&find.focus_handle(cx), cx),
            Dialog::Safety(safety) => match safety.fields.first() {
                Some(field) => window.focus(&field.focus_handle(cx), cx),
                None => window.focus(&self.dialog_focus, cx),
            },
            Dialog::Form(form) => match form.fields.first() {
                Some(field) => window.focus(&field.focus_handle(cx), cx),
                None => window.focus(&self.dialog_focus, cx),
            },
            Dialog::LinkCall(Step::Invite { find, .. }) => window.focus(&find.focus_handle(cx), cx),
            Dialog::Forward { find, .. } | Dialog::Topic { find, .. } => window.focus(&find.focus_handle(cx), cx),
            Dialog::Hand(hand) => window.focus(&hand.find.focus_handle(cx), cx),
            Dialog::Pay(bill) => {
                let field = bill.focus(cx).unwrap_or_else(|| self.dialog_focus.clone());
                window.focus(&field, cx)
            }
            Dialog::Business(ask) => window.focus(&ask.focus(cx).unwrap_or_else(|| self.dialog_focus.clone()), cx),
            // Otherwise Enter would send what is in the composer.
            _ => window.focus(&self.dialog_focus, cx),
        }
    }

    /// A field of a box. Enter in it presses the main button.
    pub fn box_field(
        &self,
        hint: &'static str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        self.box_input(TextInput::new, hint, text, window, cx)
    }

    /// The same for what nobody may read over the shoulder: Ui::PasswordInput
    pub fn box_secret(
        &self,
        hint: &'static str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        self.box_input(|hint, cx| TextInput::new(hint, cx).masked(), hint, text, window, cx)
    }

    fn box_input(
        &self,
        new: impl FnOnce(&'static str, &mut Context<TextInput>) -> TextInput,
        hint: &'static str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        let field = cx.new(|cx| new(hint, cx));
        field.update(cx, |field, cx| field.set(text, cx));
        cx.subscribe_in(&field, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Submitted) {
                this.confirm(window, cx);
            }
        })
        .detach();
        field
    }

    pub fn ask_contact(&mut self, user: i64, window: &mut Window, cx: &mut Context<Self>) {
        let person = self.people.get(&user).cloned().unwrap_or_default();
        let first = self.box_field(t("lng_passport_first_name"), &person.first, window, cx);
        let last = self.box_field(t("lng_passport_last_name"), &person.last, window, cx);
        self.ask(Dialog::Contact { user, first, last, share: false }, window, cx);
    }

    /// The keys of the open box. Tab goes from a field or a button to the
    /// next one and never leaves the box: FocusNextPrevChildBlocked. So do
    /// the arrows, unless a field has them for its text.
    pub fn dialog_key(&mut self, key: &str, shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dates_key(key, cx) || self.picker_key(key, window, cx) || self.accent_key(key, window, cx) {
            return true;
        }
        if self.font_key(key, cx) {
            return true;
        }
        let writing = typing(window);
        let forward = match key {
            "tab" => !shift,
            "down" if !writing => true,
            "up" if !writing => false,
            _ => return false,
        };
        step_focus(forward, &self.dialog_focus.clone(), window, cx);
        cx.notify();
        true
    }

    /// The arrows in a box with a list of chats choose a row of it, and Enter
    /// takes that row, while the field above the list keeps the focus:
    /// ShareBox::keyPressEvent.
    fn picker_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let picker = &cx.global::<Keys>().picker;
        let (count, at) = (picker.rows.len(), picker.at);
        let chosen = at.and_then(|at| Some((*picker.rows.get(at)?, picker.pick.clone()?)));
        if count == 0 {
            return false;
        }
        // A button that Tab has come to is pressed by Enter itself.
        let own = typing(window) || self.dialog_focus.is_focused(window);
        // activateSkipPage: about as many rows as the list shows
        const PAGE: usize = 6;
        let to = match (key, at) {
            ("down", None) | ("pagedown", None) => 0,
            ("down", Some(at)) => at + 1,
            ("up", Some(at)) => at.saturating_sub(1),
            ("pagedown", Some(at)) => at + PAGE,
            ("pageup", Some(at)) => at.saturating_sub(PAGE),
            ("enter", Some(_)) if own => {
                if let Some((id, pick)) = chosen {
                    pick(self, id, window, cx);
                }
                // Held on, Enter would press the button of the next box.
                Keys::spend(cx);
                return true;
            }
            _ => return false,
        };
        let to = to.min(count - 1);
        let picker = &mut cx.global_mut::<Keys>().picker;
        picker.at = Some(to);
        picker.scroll.scroll_to_item(to);
        cx.notify();
        true
    }

    /// Esc first empties the field that filters the list of a box:
    /// PeerListBox::keyPressEvent.
    pub fn clear_dialog_query(&mut self, cx: &mut Context<Self>) -> bool {
        let field = match &self.dialog {
            Some(Dialog::Forward { find, .. } | Dialog::Topic { find, .. }) => find.clone(),
            Some(Dialog::LinkCall(Step::Invite { find, .. })) => find.clone(),
            Some(Dialog::Hand(hand)) => hand.find.clone(),
            Some(Dialog::Except(except)) => except.find.clone(),
            Some(Dialog::Business(ask)) => match ask.find() {
                Some(find) => find.clone(),
                None => return false,
            },
            Some(Dialog::Country(find)) => find.clone(),
            Some(Dialog::Font(fonts)) => fonts.find().clone(),
            Some(Dialog::Manage(manage)) => match manage.find() {
                Some(find) => find.clone(),
                None => return false,
            },
            Some(Dialog::Contacts(contacts)) => match contacts.find() {
                Some(find) => find.clone(),
                None => return false,
            },
            _ => return false,
        };
        let full = !field.read(cx).text().is_empty();
        if full {
            field.update(cx, |field, cx| field.set("", cx));
            cx.notify();
        }
        full
    }

    /// Closes the open box. The box that it lay over is open again.
    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The gallery of wallpapers is behind the one that is tried on.
        if self.wallpapers_back() || self.manage_answered() || self.export_back() {
            return cx.notify();
        }
        self.close_top(window, cx);
    }

    /// Closes all the boxes, as a click beside the box does and as whatever
    /// leads elsewhere has to: LayerStackWidget::backgroundClicked.
    pub fn close_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wallpapers_back() {
            return cx.notify();
        }
        self.boxes.under.clear();
        self.close_top(window, cx);
    }

    /// BoxContent::closeBox for a box that may lie under another one: there
    /// it goes quietly, and the box over it stays.
    pub fn close_box(&mut self, is: impl Fn(&Dialog) -> bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.as_ref().is_some_and(&is) {
            return self.close_dialog(window, cx);
        }
        self.boxes.under.retain(|(dialog, _)| !is(dialog));
    }

    /// The boxes are gone with what they were about: no focus is given back.
    pub fn drop_boxes(&mut self) {
        self.boxes.clear(&mut self.dialog);
    }

    fn close_top(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.global_mut::<Keys>().picker = Default::default();
        let (closed, focus) = self.boxes.close(&mut self.dialog);
        // Nobody knows yet how a payment ends that has been sent.
        if let Some(Dialog::Pay(bill)) = &closed
            && bill.is_asked_by_app()
            && bill.busy.is_some()
            && let Some(crate::bots::webapp::Pending::Invoice(_, status)) = &mut self.web_pending
        {
            *status = "pending";
        }
        // What a mini app waits for ends with its own box, or with the last one.
        if self.dialog.is_none() || matches!(&closed, Some(Dialog::Pay(bill)) if bill.is_asked_by_app()) {
            self.cancel_pending();
        }
        match (&self.dialog, focus) {
            // A late answer has closed it: `bring` chooses the focus later.
            _ if !self.is_in_front() => {}
            (Some(_), Some(focus)) => window.focus(&focus, cx),
            (Some(under), None) => self.box_focus(under, window, cx),
            (None, _) if self.settings.is_some() => window.focus(&self.root_focus, cx),
            (None, _) => {
                let field = if self.photos.is_empty() { &self.composer } else { &self.caption };
                window.focus(&field.focus_handle(cx), cx);
            }
        }
        if let Some(Dialog::Contacts(crate::people::contacts::Contacts::Making(page))) = &closed {
            self.making_closed(page, window, cx);
        }
        // Nobody was chosen, so nobody gets what was to be passed on or answered.
        if let Some(Dialog::Talks { chat }) = &closed {
            self.passing.waiting.remove(&(*chat, 0));
            self.passing.away.remove(&(*chat, 0));
        }
        if matches!(&closed, Some(Dialog::Export)) {
            self.export.closed();
        }
        if let Some(Dialog::ThemeKeep(keep)) = &closed {
            keep.back(cx);
        }
        cx.notify();
    }

    /// The main button of the open box was pressed.
    pub fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Dialog::Hand(hand)) = &mut self.dialog
            && hand.misses()
        {
            return cx.notify();
        }
        match &self.dialog {
            None
            | Some(Dialog::Pick { .. } | Dialog::Topic { .. } | Dialog::SendText(_) | Dialog::SendFiles(_) | Dialog::ToFolder { .. }) => return,
            Some(Dialog::LinkCall(Step::Invite { to, .. })) if to.is_empty() => return,
            // It has to stay open when a chat refuses the messages.
            Some(Dialog::Forward { .. }) => return self.passing_submit(Default::default(), window, cx),
            Some(Dialog::Later { .. }) => return,
            Some(Dialog::Seen { .. } | Dialog::Dates { .. } | Dialog::Sender { .. }) => return,
            Some(Dialog::Secret(Ask::Timer { .. } | Ask::Key { .. })) => return,
            Some(Dialog::When(_)) => {
                self.use_time(window, cx);
                return;
            }
            Some(Dialog::Manage(_)) => {
                self.submit_manage(window, cx);
                return;
            }
            Some(Dialog::Poll(_)) => {
                self.send_poll(window, cx);
                return;
            }
            Some(Dialog::Folder(_)) => {
                self.save_folder(window, cx);
                return;
            }
            Some(Dialog::Contact { first, .. }) if first.read(cx).text().trim().is_empty() => {
                self.notify_user(t("own_enter_a_name_2").into(), cx);
                return;
            }
            Some(Dialog::Link { .. }) => {
                self.put_link(window, cx);
                return;
            }
            Some(Dialog::Form(_)) => {
                self.submit_form(window, cx);
                return;
            }
            Some(Dialog::Safety(_)) => return self.safety_submit(window, cx),
            Some(Dialog::Business(_)) => return self.business_submit(window, cx),
            Some(Dialog::Status(_) | Dialog::Calls(_)) => return,
            Some(Dialog::Stickers(set)) if set.installed && !set.official && set.order.is_none() => {
                let (ids, title) = (vec![set.id], Some(set.title.clone()));
                let ask = About::Change { ids, title, change: Change::Remove };
                self.ask_about_stickers(ask, window, cx);
                return;
            }
            Some(Dialog::OwnChannel(_) | Dialog::AttachedSets(_)) => return,
            Some(Dialog::Task { field, .. } | Dialog::SetName { field, .. } | Dialog::Album { field, .. })
                if field.read(cx).text().trim().is_empty() =>
            {
                return;
            }
            Some(Dialog::Rate(rating)) if rating.stars == 0 => return,
            Some(Dialog::Story(post)) if post.is_busy() => return,
            Some(Dialog::Export) => return self.export_submit(window, cx),
            Some(Dialog::FaceCamera) => return self.face_snap(window, cx),
            Some(Dialog::FaceMaker) => return self.face_submit(window, cx),
            Some(Dialog::Card) => return,
            Some(Dialog::Proxies(_)) => {
                self.submit_proxy(window, cx);
                return;
            }
            Some(Dialog::Contacts(_)) => {
                self.submit_contacts(window, cx);
                return;
            }
            // A link to a folder needs a choice of chats first, and the button
            // for it is among the links.
            Some(Dialog::Idle(_) | Dialog::Speaker { .. } | Dialog::FolderLinks(_)) => return,
            Some(Dialog::OfferBirthday { .. }) => {
                self.offer_birthday(window, cx);
                return;
            }
            Some(Dialog::Journal(_)) => {
                self.load_journal(cx);
                return;
            }
            // Enter in a field never pays, it only keeps a price that was typed.
            Some(Dialog::Pay(bill)) => {
                // Nothing is paid with Enter.
                let free = match &bill.page {
                    crate::stars::sheet::Page::Price(_) => true,
                    crate::stars::sheet::Page::Gift(page) => matches!(**page, crate::gifts::Page::Name(_)),
                    _ => false,
                };
                if free {
                    self.star_press(bill.serial, window, cx);
                }
                return;
            }
            Some(Dialog::NewStickers(_)) => {
                self.submit_stickers(window, cx);
                return;
            }
            Some(Dialog::Report(_)) => {
                self.submit_report(window, cx);
                return;
            }
            Some(Dialog::Code { .. }) => {
                self.put_code(window, cx);
                return;
            }
            Some(Dialog::Wallpaper(_)) => {
                self.wallpaper_apply(window, cx);
                return;
            }
            _ => {}
        }
        let Some(dialog) = self.dialog.take() else { return };
        // An answer ends what the boxes were about, so those under this one
        // are closed with it. A box that only tells something closes alone,
        // and what a mini app waits for under it goes on waiting. So does the
        // box of a story, when it is chosen who may see it, the list of those
        // who ask to be let in, and the photo whose colours are mixed.
        let tells = matches!(dialog, Dialog::Alert(_) | Dialog::Notice(_) | Dialog::Qr(_) | Dialog::Open(_))
            || matches!(dialog, Dialog::Sure(crate::groups::manage::Sure::Everybody { .. }))
            || self.boxes.under.iter().any(|(under, _)| matches!(under, Dialog::Story(_) | Dialog::Calls(_) | Dialog::FaceMaker));
        if !tells {
            self.web_pending = None;
            self.boxes.under.clear();
        }
        self.close_dialog(window, cx);
        match dialog {
            Dialog::Delete { chat, messages, revoke, .. } => {
                self.delete_messages(chat, messages, revoke, cx)
            }
            Dialog::Block { user } => self.set_blocked(user, true, cx),
            Dialog::Erase { chat, remove, revoke, .. } => {
                self.erase_chat(chat, remove, revoke, cx)
            }
            Dialog::Leave { chat } => self.quit_chat(chat, cx),
            Dialog::EndRoom { room, .. } => self.end_room(room, cx),
            Dialog::LinkCall(step) => self.do_link_call(step, cx),
            Dialog::Contact { user, first, last, share } => {
                let first = first.read(cx).text().trim().to_string();
                let last = last.read(cx).text().trim().to_string();
                self.add_contact(user, first, last, share, cx);
            }
            Dialog::RemoveContact { user } => self.remove_contact(user, cx),
            Dialog::Quit(_, again) => self.quit_now(again, window, cx),
            Dialog::Crashed(told) => Self::copy_crash(told, cx),
            Dialog::Share { user, to } => self.share_contact(user, to, cx),
            Dialog::Open(url) => self.open_address(&url, cx),
            Dialog::Phone { bot } => self.share_contact(self.me, bot, cx),
            Dialog::App(launch) => self.start_app(launch, window, cx),
            Dialog::Hand(hand) => self.hand_over(hand, cx),
            Dialog::Pin { chat, message, more } => self.pin(chat, message, more, cx),
            Dialog::Unpin { chat, message } => self.unpin(chat, message, cx),
            Dialog::DeleteFolder { id, left } => self.folder_drop_agreed(id, left, window, cx),
            Dialog::Story(post) => self.publish_story(post, cx),
            Dialog::DeleteStory(story) => self.delete_story(story, cx),
            Dialog::Task { chat, message, field } => {
                let text = field.read(cx).text().trim().to_string();
                self.add_task(chat, message, text, cx);
            }
            Dialog::Stickers(set) => self.keep_set(set, cx),
            Dialog::AutoNight(theme) => self.theme_auto_off(theme, cx),
            Dialog::ThemeFile(file) => self.theme_file_try(file, window, cx),
            Dialog::ThemeKeep(keep) => self.theme_file_keep(keep, cx),
            Dialog::Accent(editor) => self.accent_save(&editor, cx),
            Dialog::Font(fonts) => self.font_save(fonts.family(), cx),
            Dialog::Wallpaper(_) => {}
            Dialog::Rate(rating) => self.send_rating(rating, cx),
            Dialog::Album { id, story, field } => {
                let name = field.read(cx).text().trim().to_string();
                self.save_album(id, story, name, cx);
            }
            Dialog::SetName { name, field } => {
                let title = field.read(cx).text().trim().to_string();
                self.rename_set(name, title, cx);
            }
            Dialog::Gif { gif, field } => {
                let caption = field.read(cx).written().trim();
                self.send_gif_with(&gif, caption, cx);
            }
            Dialog::Translation(translation) => {
                if let Some(Ok(text)) = translation.result.filter(|_| !translation.kept) {
                    self.copy_text(text, cx);
                }
            }
            Dialog::Link { .. } | Dialog::Code { .. } | Dialog::Folder(_) | Dialog::ToFolder { .. } => {}
            Dialog::Pick { .. } | Dialog::SendText(_) | Dialog::SendFiles(_) | Dialog::Qr(_) | Dialog::Alert(_) | Dialog::Notice(_) | Dialog::Look { .. } | Dialog::Talks { .. } => {}
            Dialog::QuickAction | Dialog::Face { .. } => {}
            Dialog::Names | Dialog::OfferBirthday { .. } => {}
            Dialog::Login(login) => self.do_login(login, window, cx),
            Dialog::Crowd(_) | Dialog::Report(_) | Dialog::AboutAds(_) | Dialog::Proxies(_) => {}
            Dialog::UseProxy(offer) => self.use_proxy(offer.proxy, cx),
            Dialog::Language(tongue) => self.interface_choose(tongue, true, window, cx),
            Dialog::Restart(switch) => self.interface_restart(switch, window, cx),
            Dialog::Contacts(_) | Dialog::Idle(_) => {}
            Dialog::Saved | Dialog::Tune(_) => {}
            Dialog::Journal(_) | Dialog::Speaker { .. } => {}
            Dialog::Stats(stats) => self.leave_stats(&stats, window, cx),
            Dialog::FolderLinks(_) => {}
            Dialog::FolderInvite(invite) => self.accept_folder(invite, cx),
            Dialog::LeaveSite { id, .. } => self.leave_site(id, cx),
            Dialog::Safety(_) => {}
            Dialog::Devices | Dialog::ShowScreen | Dialog::Later { .. } => {}
            Dialog::When(_) | Dialog::Poll(_) | Dialog::Manage(_) | Dialog::Forward { .. } | Dialog::Topic { .. } => {}
            Dialog::Seen { .. } | Dialog::Export | Dialog::FaceCamera | Dialog::FaceMaker | Dialog::Card => {}
            Dialog::Status(_) | Dialog::Calls(_) => {}
            Dialog::OwnChannel(_) | Dialog::AttachedSets(_) | Dialog::NewStickers(_) => {}
            Dialog::Dates { .. } | Dialog::Sender { .. } => {}
            Dialog::Sure(sure) => self.do_sure(sure, window, cx),
            Dialog::Secret(ask) => self.do_secret(ask, window, cx),
            Dialog::StopPoll { chat, message } => self.end_poll(chat, message, cx),
            Dialog::EndSession { id } => self.end_session(id, cx),
            Dialog::LogOut => self.log_out(cx),
            Dialog::ClearStorage => self.clear_storage(cx),
            Dialog::ResetNotifications => self.reset_notifications(cx),
            Dialog::Except(except) => self.save_except(except, window, cx),
            Dialog::Form(_) | Dialog::Country(_) | Dialog::Pay(_) | Dialog::Business(_) => {}
            Dialog::ResetKeys => self.reset_shortcuts(cx),
            Dialog::CancelEdit if self.editing.is_none() => self.suggest_cancel(cx),
            Dialog::CancelEdit => self.cancel_edit(cx),
            Dialog::Discard(asked) => self.discard_recording(asked, window, cx),
        }
    }

    /// The open box, or the one that has just been closed and fades away.
    pub fn render_boxes(
        &mut self,
        scale: f32,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // A box that was taken away without `close_dialog` takes the ones
        // under it along.
        if self.dialog.is_none() {
            self.boxes.under.clear();
        }
        // The pages for signing in are left behind with what they remembered.
        if self.login.is_none() {
            self.intro_forget();
        }
        let last = self.boxes.gone.step_for(self.dialog.as_ref(), now, anim::BOX_DURATION);
        let seen = last.as_ref().map(|(_, seen)| *seen);
        if let Some((last, _)) = last {
            window.request_animation_frame();
            self.dialog = Some(last);
        }
        cx.global_mut::<crate::app::keys::Keys>().picker.window = window.viewport_size().height.as_f32();
        let drawn = anim::with_seen(seen, || self.render_dialog(scale, cx));
        if seen.is_some() {
            self.dialog = None;
        }
        // The boxes under it are laid out too, though nobody sees them, so
        // that their lists stay where they were scrolled to.
        let mut covered = Vec::new();
        // The arrows stay with the list of the top one.
        let picker = |cx: &mut Context<Self>| {
            let picker = &cx.global::<Keys>().picker;
            (picker.rows.clone(), picker.at, picker.pick.clone())
        };
        let list = picker(cx);
        for at in 0..self.boxes.under.len() {
            let under = self.boxes.under[at].0.clone();
            let top = self.dialog.replace(under);
            covered.extend(self.render_dialog(scale, cx));
            self.dialog = top;
        }
        let picker = &mut cx.global_mut::<Keys>().picker;
        (picker.rows, picker.at, picker.pick) = list;
        match covered.is_empty() {
            true => drawn,
            false => Some(div().absolute().inset_0().children(drawn).child(div().hidden().children(covered)).into_any_element()),
        }
    }

    fn render_dialog(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog.as_ref()?;
        let name = |id: i64| match (self.people.get(&id), self.chat(id)) {
            (_, Some(chat)) => chat.title.clone(),
            (Some(person), _) => person.name.clone(),
            _ => String::new(),
        };
        let text = |text: String| label(&text);
        let look_for = |input: &Entity<TextInput>| div().mx(px(-24.)).child(search(input));
        // The questions that Telegram Desktop asks without a title have an
        // empty one here.
        let (title, body, action, color) = match dialog {
            Dialog::Delete { chat, messages, revoke, choice } => {
                let one = messages.len() == 1;
                let what = batch::messages(messages.len());
                let note = match (choice, revoke) {
                    (true, _) => "",
                    (false, true) if one => t("own_it_will_disappear_for"),
                    (false, true) => t("own_they_will_disappear_for"),
                    (false, false) if one => t("own_it_will_stay_for"),
                    (false, false) => t("own_they_will_stay_for"),
                };
                let note = say("own_delete", &[("what", &what), ("note", &note)]);
                // DeleteMessagesBox::paidPostType asks it in a box of its own.
                let loses = self.suggest_loses(*chat, messages);
                let private = self.chat(*chat).is_some_and(|chat| chat.kind == ChatKind::Private);
                let label = if private {
                    say("own_also_delete_for", &[("value", &name(*chat))])
                } else {
                    t("lng_delete_for_everyone_check").into()
                };
                let body = text(note).children(loses.map(|(_, words)| div().pt(px(12.)).child(emoji::rich(words)))).when(*choice, |el| {
                    el.child(checkbox("revoke", label, *revoke, scale).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(Dialog::Delete { revoke, .. }) = &mut this.dialog {
                                *revoke = !*revoke;
                            }
                            cx.notify();
                        },
                    )))
                });
                match loses {
                    Some((title, _)) => (title, body, t("lng_suggest_warn_delete_anyway"), "attentionButtonFg"),
                    None => ("", body, t("lng_box_delete"), "attentionButtonFg"),
                }
            }
            Dialog::Erase { chat, remove, revoke, choice } => {
                let title = self.chat_name(*chat);
                let note = if *remove {
                    say("own_delete_the_chat_with", &[("title", &title)])
                } else {
                    say("own_delete_all_messages_in", &[("title", &title)])
                };
                let body = text(note).when(*choice, |el| {
                    let label = say("own_also_delete_for_2", &[("title", &title)]);
                    el.child(checkbox("erase-both", label, *revoke, scale).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(Dialog::Erase { revoke, .. }) = &mut this.dialog {
                                *revoke = !*revoke;
                            }
                            cx.notify();
                        },
                    )))
                });
                let (head, action) = if *remove {
                    (t("own_deleting_a_chat"), t("lng_box_delete"))
                } else {
                    (t("own_clearing_history"), t("lng_call_box_clear_button"))
                };
                (head, body, action, "attentionButtonFg")
            }
            Dialog::Leave { chat } => {
                let channel = self.chat(*chat).is_some_and(|chat| chat.kind == ChatKind::Channel);
                let (head, what) =
                    if channel { (t("own_leaving_a_channel"), t("lng_channel_badge")) } else { (t("own_leaving_a_group"), t("own_the_group")) };
                let note = say("own_leave", &[("what", &what), ("value", &self.chat_name(*chat))]);
                (head, text(note), t("lng_profile_action_short_leave"), "attentionButtonFg")
            }
            Dialog::LinkCall(step) => self.link_call_box(step, scale, cx),
            Dialog::EndRoom { chat: 0, .. } => (
                self.room_word(0),
                text(t("own_end_this_call_for").into()),
                t("own_end"),
                "attentionButtonFg",
            ),
            Dialog::EndRoom { chat, .. } => {
                let note = say("own_end_the_call_in_for", &[("value", &self.chat_name(*chat))]);
                (self.room_word(*chat), text(note), t("own_end"), "attentionButtonFg")
            }
            Dialog::Block { user } => (
                t("own_blocking"),
                text(say("own_will_no_longer_be", &[("value", &name(*user))])),
                t("lng_blocked_list_confirm_ok"),
                "attentionButtonFg",
            ),
            Dialog::Contact { user, first, last, share } => {
                let label = say("own_show_my_number", &[("value", &name(*user))]);
                let body = div().child(field(first)).child(field(last)).child(
                    checkbox("share-phone", label, *share, scale).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(Dialog::Contact { share, .. }) = &mut this.dialog {
                                *share = !*share;
                            }
                            cx.notify();
                        },
                    )),
                );
                (t("lng_add_contact_button"), body, t("lng_about_done"), "lightButtonFg")
            }
            Dialog::Link { text, url, .. } => {
                let body = div().child(field(text)).child(field(url));
                (t("lng_create_group_link"), body, t("lng_about_done"), "lightButtonFg")
            }
            Dialog::Code { language, .. } => {
                let body = text(t("own_the_lines_will_become").into())
                    .child(field(language));
                (t("own_block_of_code"), body, t("lng_about_done"), "lightButtonFg")
            }
            Dialog::RemoveContact { user } => (
                t("own_deleting_a_contact"),
                text(say("own_delete_from_contacts", &[("value", &name(*user))])),
                t("lng_box_delete"),
                "attentionButtonFg",
            ),
            Dialog::Quit(breaks, _) => {
                let (note, action) = breaks.words();
                ("", text(note.into()), action, "attentionButtonFg")
            }
            Dialog::Crashed(told) => (t("own_crash_title"), Self::crash_box(told), t("lng_context_copy_text"), "lightButtonFg"),
            Dialog::SendText(written) => {
                let sent = written.clone();
                let list = self.chat_picker("", &[], cx, move |this, to, window, cx| {
                    this.close_dialog(window, cx);
                    this.open_with(to, &sent, window, cx);
                });
                let preview = text(written.text.to_string()).line_clamp(3);
                let preview = preview.mb(px(10.)).text_color(c("windowSubTextFg"));
                (t("own_send_to"), div().child(preview).child(list), "", "lightButtonFg")
            }
            Dialog::SendFiles(files) => {
                let sent = files.clone();
                let list = self.chat_picker("", &[], cx, move |this, to, window, cx| {
                    this.close_dialog(window, cx);
                    this.open(to, window, cx);
                    let files = sent.iter().cloned().map(crate::media::attach::Source::File).collect();
                    this.attach_there(to, files, window, cx);
                });
                let names: Vec<_> = files.iter().filter_map(|file| file.file_name()).map(|name| name.to_string_lossy()).collect();
                let preview = text(names.join(", ")).line_clamp(3);
                let preview = preview.mb(px(10.)).text_color(c("windowSubTextFg"));
                (t("own_send_to"), div().child(preview).child(list), "", "lightButtonFg")
            }
            Dialog::Pick { user } => {
                let user = *user;
                let list = self.chat_picker("", &[], cx, move |this, to, window, cx| {
                    this.ask(Dialog::Share { user, to }, window, cx)
                });
                (t("own_send_the_contact_to"), list, "", "lightButtonFg")
            }
            Dialog::Forward { parcel, find, to } => {
                let query = find.read(cx).text().to_string();
                let list = self.chat_picker(&query, to, cx, |this, id, _, cx| {
                    if let Some(Dialog::Forward { to, .. }) = &mut this.dialog {
                        match to.iter().position(|other| *other == id) {
                            Some(at) => drop(to.remove(at)),
                            None => to.push(id),
                        }
                    }
                    cx.notify();
                });
                let names: Vec<String> = to.iter().map(|id| self.chat_name(*id)).collect();
                let what = batch::messages(parcel.messages.len());
                let note = (!to.is_empty()).then(|| {
                    let line = say("own_forward", &[("what", &what), ("value", &names.join(", "))]);
                    div().mt(px(10.)).line_clamp(2).child(emoji::text(&line))
                });
                let body = div().child(look_for(find)).child(list.mt(px(8.))).children(note).when(
                    parcel.may_hide,
                    |el| {
                        let label = t("own_without_the_name_of").to_string();
                        el.child(checkbox("nameless", label, parcel.nameless, scale).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(Dialog::Forward { parcel, .. }) = &mut this.dialog {
                                    parcel.nameless = !parcel.nameless;
                                }
                                cx.notify();
                            }),
                        ))
                    },
                );
                let action = if to.is_empty() { "" } else { t("lng_context_forward_msg") };
                let title = if self.passing.answers { t("lng_reply_in_another_chat") } else { t("lng_forward_choose") };
                (title, body, action, "lightButtonFg")
            }
            Dialog::Topic { chat, find } => {
                let chat = *chat;
                let query = find.read(cx).text().to_string();
                let list = self.topic_picker(chat, &query, scale, cx, move |this, id, window, cx| {
                    this.passing_topic(chat, id as i32, window, cx)
                });
                let body = div().child(look_for(find)).child(list.mt(px(8.)));
                (crate::kit::lang::t("lng_forward_choose"), body, "", "lightButtonFg")
            }
            Dialog::Pin { chat, more, .. } => {
                let label = match self.chat(*chat).map(|chat| chat.kind) {
                    Some(ChatKind::Group) => Some(t("own_notify_the_members").to_string()),
                    Some(ChatKind::Private) if *chat != self.me => {
                        Some(say("own_also_pin_for", &[("value", &name(*chat))]))
                    }
                    _ => None,
                };
                let body = text(t("lng_pinned_pin_sure").into()).children(label.map(|label| {
                    checkbox("pin-more", label, *more, scale).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(Dialog::Pin { more, .. }) = &mut this.dialog {
                                *more = !*more;
                            }
                            cx.notify();
                        },
                    ))
                }));
                ("", body, t("lng_context_pin_msg"), "lightButtonFg")
            }
            Dialog::Unpin { .. } => (
                "",
                text(t("lng_pinned_unpin_sure").into()),
                t("lng_context_unpin_from_top"),
                "lightButtonFg",
            ),
            Dialog::When(when) => (when.title(), self.when_box(when, cx), t("lng_about_done"), "lightButtonFg"),
            Dialog::Seen { people } => (t("own_who_has_read"), self.seen_box(people, cx), "", "lightButtonFg"),
            Dialog::Sender { people } => (t("own_from_whom"), self.sender_box(people, cx), "", "lightButtonFg"),
            Dialog::Dates { year, month, day, pick } => (
                if pick.is_some() { t("own_delete_by_days") } else { t("own_go_to_date") },
                self.dates_box(*year, *month, *day, pick.as_deref(), scale, cx),
                "",
                "lightButtonFg",
            ),
            Dialog::Later { chat } => {
                (t("lng_scheduled_messages"), self.later_box(*chat, cx), "", "lightButtonFg")
            }
            Dialog::Poll(making) => {
                use crate::kit::lang::t;
                let (head, action) = match making.list {
                    Some(_) if making.edits.is_some() => (t("lng_todo_create_title"), t("lng_settings_save")),
                    Some(_) => (t("lng_todo_create_title"), t("lng_todo_create_button")),
                    None => (t("lng_polls_create_title"), t("lng_ai_compose_tone_create")),
                };
                (head, self.poll_box(making, scale, cx), action, "lightButtonFg")
            }
            Dialog::Manage(manage) => {
                let (title, action) = self.manage_words(manage);
                (title, self.manage_box(manage, cx), action, "lightButtonFg")
            }
            Dialog::Sure(sure) => {
                let (title, _, action) = self.sure_words(sure);
                use crate::groups::manage::Sure;
                // These are asked about with the usual button.
                use crate::stickers::ask::{Ask, Change};
                let usual = matches!(
                    sure,
                    Sure::ReadAll { .. }
                        | Sure::HideSeen(_)
                        | Sure::Stickers(Ask::ResetRecent | Ask::Change { change: Change::Archive, .. })
                );
                let color = if usual { "lightButtonFg" } else { "attentionButtonFg" };
                (title, self.sure_box(sure, scale, cx), action, color)
            }
            Dialog::Secret(ask) => self.secret_box(*ask, cx),
            Dialog::StopPoll { .. } => (
                "",
                text(t("own_stop_the_poll_nobody").into()),
                t("lng_bot_languages_stop"),
                "attentionButtonFg",
            ),
            Dialog::Share { user, to } => (
                t("own_sending_a_contact"),
                text(say("own_send_the_contact_to_the", &[("value", &name(*user)), ("value2", &self.chat_name(*to))])),
                t("lng_about_random_send"),
                "lightButtonFg",
            ),
            Dialog::Qr(link) => {
                let body = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.))
                    .child(qr(link, scale))
                    .child(link.clone());
                (t("own_qr_code"), body, "", "lightButtonFg")
            }
            Dialog::Open(url) => {
                let address = div()
                    .id("address")
                    .mt(px(8.))
                    .max_h(px(160.))
                    .overflow_y_scroll()
                    .text_color(c("windowActiveTextFg"))
                    .child(url.clone());
                let body = text(t("own_open_this_link_in").into())
                    .child(crate::kit::scroll::scrolled("address-scroll", address, |bar| bar.solid().edges()));
                ("", body, t("lng_animated_emoji_saved_open"), "lightButtonFg")
            }
            Dialog::Alert(message) => ("", text(message.clone()), "", "lightButtonFg"),
            Dialog::Phone { bot } => (
                "",
                text(say("own_send_your_phone_number", &[("value", &name(*bot))])),
                t("lng_about_random_send"),
                "lightButtonFg",
            ),
            Dialog::Folder(editing) => {
                let body = self.folder_box(editing, scale, cx);
                let (head, action) = match (editing.page, editing.id) {
                    (Page::Chats { inside: true }, _) => (t("lng_filters_include_title"), t("lng_about_done")),
                    (Page::Chats { inside: false }, _) => (t("own_chats_not_for_the"), t("lng_about_done")),
                    (Page::Main, None) => (t("lng_filters_new"), t("lng_ai_compose_tone_create")),
                    (Page::Main, Some(_)) => (t("own_editing_a_folder"), t("lng_ai_compose_tone_save")),
                };
                (head, body, action, "lightButtonFg")
            }
            Dialog::DeleteFolder { id, .. } => {
                let folder = self.folders.iter().find(|folder| folder.id == *id);
                let note = match folder.is_some_and(|folder| folder.links) {
                    true => crate::kit::lang::t("lng_filters_delete_sure").to_string(),
                    false => {
                        let name = folder.map(|folder| folder.name.as_str()).unwrap_or_default();
                        say("own_delete_the_folder_its", &[("name", &name)])
                    }
                };
                ("", text(note), t("lng_box_delete"), "attentionButtonFg")
            }
            Dialog::Story(post) => {
                let (title, action, color) = self.story_titles(post);
                (title, self.story_box(post, scale, cx), action, color)
            }
            Dialog::EndSession { id } => {
                let what = if id.is_some() { t("own_this_session") } else { t("own_all_sessions_except_this") };
                let note = say("own_end_you_will_have", &[("what", &what)]);
                ("", text(note), t("own_end"), "attentionButtonFg")
            }
            Dialog::LogOut => {
                let note = t("own_log_out_of_the");
                ("", text(note.into()), t("own_log_out"), "attentionButtonFg")
            }
            Dialog::ResetNotifications => {
                let note = t("own_turn_on_notifications_for");
                (t("own_notifications"), text(note.into()), t("lng_background_reset_default"), "attentionButtonFg")
            }
            Dialog::ClearStorage => {
                let note = crate::media::cache::question();
                (t("own_clearing_storage"), text(note), t("lng_box_delete"), "attentionButtonFg")
            }
            Dialog::Form(form) => {
                let (title, action, color) = crate::settings::account::form_words(form);
                (title, self.form_box(form, cx), action, color)
            }
            Dialog::Except(except) => {
                (except.title(), self.except_box(except, scale, cx), t("lng_ai_compose_tone_save"), "lightButtonFg")
            }
            Dialog::Country(find) => {
                (crate::kit::lang::t("lng_country_select"), self.country_box(find, cx), "", "lightButtonFg")
            }
            Dialog::Crowd(crowd) => {
                let (title, body) = self.crowd_box(crowd, cx);
                (title, body, "", "lightButtonFg")
            }
            Dialog::Tune(whose) => (t("lng_ringtones_box_title"), self.tune_box(*whose, scale, cx), "", "lightButtonFg"),
            Dialog::Saved => (t("own_sections_of_saved_messages"), self.saved_box(scale, cx), "", "lightButtonFg"),
            Dialog::Contacts(contacts) => {
                let (title, body, action) = self.contacts_box(contacts, cx);
                (title, body, action, contacts.color())
            }
            Dialog::FolderLinks(links) => {
                let (body, action) = self.folder_links_box(links, cx);
                (t("own_links_to_the_folder"), body, action, "lightButtonFg")
            }
            Dialog::FolderInvite(invite) => {
                let (body, action) = self.folder_invite_box(invite, cx);
                (t("own_chat_folder"), body, action, "lightButtonFg")
            }
            Dialog::NewStickers(maker) => (t("own_new_stickers"), self.maker_box(maker), t("lng_about_done"), "lightButtonFg"),
            Dialog::Task { field: words, .. } => {
                (t("own_new_task"), div().child(field(words)), t("lng_chatbots_add"), "lightButtonFg")
            }
            Dialog::Names => (t("own_usernames"), self.names_box(cx), "", "lightButtonFg"),
            Dialog::OfferBirthday { date, .. } => {
                let note = t("own_the_person_will_get");
                let body = div().child(field(date)).child(text(note.into()).mt(px(12.)));
                (t("own_suggest_a_birthday"), body, t("lng_profile_suggest_button"), "lightButtonFg")
            }
            Dialog::Journal(journal) => {
                let (body, action) = self.journal_box(journal, cx);
                (t("lng_manage_peer_recent_actions"), body, action, "lightButtonFg")
            }
            Dialog::Stats(stats) => {
                let (title, body, action) = self.stats_box(stats, cx);
                (title, body, action, "lightButtonFg")
            }
            Dialog::Speaker { chat } => {
                (t("own_send_as"), self.speaker_box(*chat, cx), "", "lightButtonFg")
            }
            Dialog::Status(statuses) => {
                (t("lng_profile_bot_emoji_status_access"), self.status_box(statuses, scale, cx), "", "lightButtonFg")
            }
            Dialog::OwnChannel(ids) => {
                (t("lng_settings_channel_label"), self.own_channel_box(ids.as_deref(), cx), "", "lightButtonFg")
            }
            Dialog::AttachedSets(sets) => {
                (t("lng_stickers_attached_sets"), self.attached_box(sets, scale, cx), "", "lightButtonFg")
            }
            Dialog::Calls(log) => (t("lng_call_box_title"), self.calls_box(log, scale, cx), "", "lightButtonFg"),
            Dialog::Hand(hand) => {
                let (title, body, action) = self.hand_box(hand, cx);
                (title, body, action, hand.color())
            }
            Dialog::Export => self.export_box(scale, cx),
            Dialog::FaceCamera => self.face_camera_box(),
            Dialog::FaceMaker => self.face_maker_box(scale, cx),
            Dialog::Card => ("", self.card_box(scale, cx), "", "lightButtonFg"),
            Dialog::Idle(idle) => (idle.title(), self.idle_box(*idle, cx), "", "lightButtonFg"),
            Dialog::Talks { chat } => (t("lng_manage_monoforum"), self.talks_box(*chat, cx), "", "lightButtonFg"),
            Dialog::Login(login) => {
                let (title, body, action) = self.login_box(login, scale, cx);
                (title, body, action, "lightButtonFg")
            }
            Dialog::QuickAction => {
                let title = crate::kit::lang::t("lng_settings_quick_dialog_action_title");
                (title, self.quick_action_box(scale, cx), "", "lightButtonFg")
            }
            Dialog::Face { user } => (t("own_contact_photo"), self.face_box(*user, cx), "", "lightButtonFg"),
            Dialog::Rate(rating) => {
                let color = if rating.stars > 0 { "lightButtonFg" } else { "windowSubTextFg" };
                (t("own_rating_of_the_call"), self.rating_box(rating, scale, cx), t("lng_about_random_send"), color)
            }
            Dialog::Album { id, field: name, .. } => {
                let head = if *id == 0 { t("lng_stories_album_new_button") } else { t("own_album_name") };
                (head, div().child(field(name)), t("lng_ai_compose_tone_save"), "lightButtonFg")
            }
            Dialog::SetName { field: name, .. } => {
                (t("lng_sticker_pack_name"), div().child(field(name)), t("lng_ai_compose_tone_save"), "lightButtonFg")
            }
            Dialog::Gif { gif, field } => {
                use crate::kit::lang::t;
                let body = self.gif_box(gif, field, scale);
                (t("lng_send_gif_with_caption"), body, t("lng_send_button"), "lightButtonFg")
            }
            Dialog::Look { chat } => (t("own_chat_theme"), self.look_box(*chat, cx), "", "lightButtonFg"),
            Dialog::Notice(words) => ("", text(words.clone()), "", "lightButtonFg"),
            // ToggleNightModeWithConfirmation
            Dialog::AutoNight(_) => {
                use crate::kit::lang::t;
                let words = text(t("lng_settings_auto_night_warning").into());
                ("", words, t("lng_settings_auto_night_disable"), "lightButtonFg")
            }
            Dialog::ThemeFile(file) => {
                (t("lng_theme_preview_title"), self.theme_file_box(file), t("lng_theme_preview_apply"), "lightButtonFg")
            }
            Dialog::ThemeKeep(keep) => {
                (t("lng_theme_sure_keep"), self.theme_keep_box(keep), t("lng_theme_keep_changes"), "lightButtonFg")
            }
            // ColorsPalette::selectCustom
            Dialog::Accent(editor) => {
                use crate::kit::lang::t;
                let mut body = self.accent_box(editor, scale, cx);
                let mut title = t("lng_settings_theme_accent_title");
                if let Some(line) = self.accent_line(editor, scale, cx) {
                    title = t("lng_chat_theme_change");
                    body = div().child(line).child(body);
                }
                if let Some(name) = &editor.name {
                    title = t("lng_theme_editor_title");
                    body = div().child(div().mb(px(8.)).text_color(c("windowSubTextFg")).child(name.clone())).child(body);
                }
                (title, body, t("lng_settings_save"), "lightButtonFg")
            }
            // ChooseFontBox
            Dialog::Font(fonts) => {
                use crate::kit::lang::t;
                (t("lng_font_box_title"), self.font_box(fonts, scale, cx), t("lng_settings_save"), "lightButtonFg")
            }
            Dialog::Wallpaper(papers) => self.wallpapers_box(papers, scale, cx),
            Dialog::Safety(safety) => self.render_safety(safety, scale, cx),
            Dialog::LeaveSite { id: 0, .. } => {
                let note = t("own_log_out_of_all_sites");
                (t("own_signing_in_to_sites"), text(note.into()), t("own_log_out"), "attentionButtonFg")
            }
            Dialog::LeaveSite { name, .. } => {
                let note = say("own_log_out_of_the_site", &[("name", &name)]);
                (t("own_signing_in_to_a_site"), text(note), t("own_log_out"), "attentionButtonFg")
            }
            Dialog::Proxies(proxies) => {
                let (body, action) = self.proxies_box(proxies, scale, cx);
                (t("own_proxy"), body, action, "lightButtonFg")
            }
            Dialog::UseProxy(offer) => (t("own_proxy"), self.offer_box(offer, cx), t("own_connect"), "lightButtonFg"),
            Dialog::Language(tongue) => {
                use crate::kit::lang::t;
                let words = self.interface_box(tongue);
                (t("lng_language_switch_title"), words, t("lng_language_switch_apply"), "lightButtonFg")
            }
            Dialog::Restart(switch) => {
                use crate::kit::lang::t;
                ("", text(switch.question()), t("lng_box_ok"), "lightButtonFg")
            }
            Dialog::Report(report) => {
                let (body, action) = self.report_box(report, cx);
                (t("lng_profile_action_short_report"), body, action, "attentionButtonFg")
            }
            Dialog::Translation(translation) => {
                let ready = matches!(translation.result, Some(Ok(_))) && !translation.kept;
                let action = if ready { t("lng_group_invite_context_copy") } else { "" };
                (translation.title, self.translation_box(translation), action, "lightButtonFg")
            }
            Dialog::Stickers(set) => {
                self.set_box(set, cx)
            }
            Dialog::Devices => (t("lng_settings_section_devices"), self.devices_box(cx), "", "lightButtonFg"),
            Dialog::ShowScreen => (t("own_what_to_show"), self.share_box(cx), "", "lightButtonFg"),
            // Apps have a box of their own: Dialog::Hand.
            Dialog::App(_) => {
                let note = t("own_open_the_game_it");
                ("", text(note.into()), t("own_play"), "lightButtonFg")
            }
            // It brings its own title and buttons.
            Dialog::Pay(_) | Dialog::AboutAds(_) => ("", div(), "", "lightButtonFg"),
            Dialog::Business(ask) => self.business_box(ask, cx),
            Dialog::DeleteStory(_) => {
                let note = t("own_delete_this_story_it");
                ("", text(note.into()), t("lng_box_delete"), "attentionButtonFg")
            }
            Dialog::ToFolder { chat } => {
                (t("own_folders_of_the_chat"), self.folder_picker(*chat, scale, cx), "", "lightButtonFg")
            }
            // MakeConfirmBox of settings_shortcuts.cpp
            Dialog::ResetKeys => {
                use crate::kit::lang::t;
                let words = text(t("lng_shortcuts_reset_sure").into());
                ("", words, t("lng_shortcuts_reset"), "lightButtonFg")
            }
            // HistoryWidget::escape
            Dialog::CancelEdit => {
                use crate::kit::lang::t;
                let words = text(t("lng_cancel_edit_post_sure").into());
                ("", words, t("lng_cancel_edit_post_yes"), "lightButtonFg")
            }
            // showDiscardBox of history_view_voice_record_bar.cpp
            Dialog::Discard(asked) => {
                use crate::kit::lang::t;
                ("", text(t(asked.words).into()), t(asked.act), "attentionButtonFg")
            }
        };
        let cancel = match dialog {
            Dialog::ThemeKeep(_) => t("lng_theme_revert"),
            Dialog::Login(login) => Self::login_no(login),
            Dialog::Safety(safety) if !action.is_empty() => Self::safety_no(safety),
            Dialog::Crashed(_) => t("lng_close"),
            Dialog::Export => self.export_refusal(!action.is_empty()),
            _ if action.is_empty() => t("lng_close"),
            _ => t("lng_cancel"),
        };
        // boxWideWidth, and nothing around what it shows
        let wallpaper = matches!(dialog, Dialog::Wallpaper(_));
        let card = matches!(dialog, Dialog::Card);
        let passing = matches!(dialog, Dialog::Forward { .. });
        // Such a box brings its buttons.
        let details = match dialog {
            Dialog::Login(login) if login.has_details() => Some(self.login_details(login, scale, cx)),
            // In a low window the whole of it is scrolled: its button is at the end.
            Dialog::Pay(bill) => {
                let room = div().id(("pay-room", bill.serial)).max_h(px(crate::ui::list_room(16., f32::MAX)));
                Some(div().child(room.overflow_y_scroll().child(self.pay_box(bill, cx))))
            }
            Dialog::AboutAds(about) => Some(self.ad_about_box(about, cx)),
            _ => None,
        };
        let has_details = details.is_some();
        let frame = div()
            // boxWidth
            .w(px(match dialog {
                Dialog::Stats(_) => crate::groups::stats::WIDTH,
                Dialog::Manage(_) | Dialog::Journal(_) => crate::groups::manage::WIDTH,
                Dialog::Wallpaper(_) | Dialog::Export | Dialog::FaceCamera => 364.,
                Dialog::FaceMaker => crate::stickers::face_maker::WIDTH,
                Dialog::Card => crate::people::card::SIDE,
                _ if has_details => 364.,
                // colorEditWidth
                Dialog::Accent(_) | Dialog::ThemeFile(_) => 390.,
                Dialog::Hand(hand) => hand.width(),
                _ => 320.,
            }))
            .rounded(px(8.)) // boxRadius
            .bg(c("boxBg"))
            .shadow(crate::kit::shadow::layer())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The gallery is as high as boxMaxListHeight where the window has the room.
            .when(wallpaper, |el| el.max_h_full().flex().flex_col())
            .when(!title.is_empty() && !has_details, |el| {
                el.child(heading(title))
            })
            // boxPadding under a title: nothing above, 8 below. Without one
            // it has 14 above, and boxTopMargin over that.
            .child(match details {
                Some(details) => details,
                None if wallpaper || card => body,
                None => {
                    let body = div().px(px(24.)).pb(px(8.)).child(body);
                    body.when(title.is_empty(), |el| el.pt(px(14. + 8.)))
                }
            })
            .when(!has_details, |el| el.child(
                buttons()
                    // addLeftButton
                    .children(self.wallpaper_share(cx).map(|share| share.mr_auto()))
                    .children(self.card_button(cx).filter(|_| card).map(|open| open.mr_auto()))
                    .child(
                        button("box-cancel", cancel, "lightButtonFg")
                            .on_click(cx.listener(|this, _, window, cx| this.refuse_box(window, cx))),
                    )
                    .when(!action.is_empty(), |el| {
                        el.child(
                            button("box-ok", action, color)
                                .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)))
                                .when(passing, |el| {
                                    el.on_mouse_down(MouseButton::Right, cx.listener(
                                        |this, event: &gpui::MouseDownEvent, _, cx| {
                                            this.passing_ask(event.position, cx)
                                        },
                                    ))
                                }),
                        )
                    }),
            ));
        // LayerStackWidget shows a box by its picture, which only becomes
        // solid in its place, linearly in boxDuration, and goes the same way.
        let frame = anim::show_as("box-in", anim::BOX_DURATION, anim::linear, frame, |el, t| el.opacity(t));
        let shade = div()
            .track_focus(&self.dialog_focus)
            // A press leaves the keys in the field: the right button, whose
            // menu gives them back to where they were.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // Paying takes a click on the button. A button that the
                // keys have come to is pressed by Enter itself.
                // Nor is a theme kept by a key that is still held.
                let paying = matches!(this.dialog, Some(Dialog::Pay(_) | Dialog::ThemeKeep(_)));
                let own = this.dialog_focus.is_focused(window);
                if event.keystroke.key == "enter" && !paying && own {
                    cx.stop_propagation();
                    this.confirm(window, cx);
                    // Held on, Enter would send what is in the field
                    // that gets the focus next.
                    Keys::spend(cx);
                }
            }))
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                // Telegram has a window of its own for it, with much to fill in.
                if !matches!(&this.dialog, Some(Dialog::Pay(bill)) if bill.is_invoice()) {
                    this.close_boxes(window, cx)
                }
            }))
            .child(frame)
            .children(anim::shield());
        // BackgroundWidget::checkWasShown: the shade comes along easeOutCirc
        // and goes linearly, as the box does.
        let shade = anim::show_as("box-shade", anim::BOX_DURATION, anim::ease_out_circ, shade, |el, t| {
            el.bg(c("layerBg").opacity(t))
        });
        Some(shade.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kinds of the open boxes, the lowest first.
    fn kinds(top: &Option<Dialog>, boxes: &Boxes) -> Vec<&'static str> {
        let open = boxes.under.iter().map(|(dialog, _)| dialog).chain(top);
        let kind = |dialog: &Dialog| match dialog {
            Dialog::Notice(_) => "notice",
            Dialog::Qr(_) => "qr",
            Dialog::LogOut => "log out",
            _ => "other",
        };
        open.map(kind).collect()
    }

    #[test]
    fn a_box_lies_over_the_open_one_and_closing_it_brings_that_back() {
        let (mut top, mut boxes) = (None, Boxes::default());
        boxes.put(&mut top, Dialog::Notice("saving".into()), None);
        boxes.put(&mut top, Dialog::LogOut, None);
        assert_eq!(kinds(&top, &boxes), ["notice", "log out"]);
        // What comes for the box that is covered reaches it there.
        let words = boxes.find(&mut top, |dialog| match dialog {
            Dialog::Notice(words) => Some(words),
            _ => None,
        });
        *words.unwrap() = "saved".into();
        assert!(boxes.find(&mut top, |dialog| matches!(dialog, Dialog::Saved).then_some(dialog)).is_none());
        // Closing the top one returns it, and the box under it is back as it is now.
        assert!(matches!(boxes.close(&mut top), (Some(Dialog::LogOut), None)));
        assert!(matches!(&top, Some(Dialog::Notice(words)) if words == "saved") && boxes.under.is_empty());
        // The last box leaves nothing open.
        assert!(matches!(boxes.close(&mut top), (Some(Dialog::Notice(_)), None)) && top.is_none());
    }

    #[test]
    fn the_next_step_of_a_box_takes_its_place_and_closing_all_leaves_nothing() {
        let (mut top, mut boxes) = (None, Boxes::default());
        for dialog in [Dialog::Notice("a".into()), Dialog::Qr("a".into()), Dialog::LogOut] {
            boxes.put(&mut top, dialog, None);
        }
        // The next step of a box that is in the stack: it and what lay over it go.
        boxes.put(&mut top, Dialog::Qr("b".into()), None);
        assert_eq!(kinds(&top, &boxes), ["notice", "qr"]);
        boxes.put(&mut top, Dialog::Qr("c".into()), None);
        assert!(matches!(&top, Some(Dialog::Qr(link)) if link == "c") && boxes.under.len() == 1);
        // Closing all of them brings nothing back.
        boxes.clear(&mut top);
        assert!(top.is_none() && boxes.under.is_empty());
        // A box that was taken away by hand left its stack: a new box does not lie over it.
        boxes.under.push((Dialog::LogOut, None));
        boxes.put(&mut top, Dialog::Saved, None);
        assert_eq!(kinds(&top, &boxes), ["other"]);
    }
}
