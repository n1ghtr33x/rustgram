//! Notifications of Windows itself, the other way to show them: they stay in
//! the notification centre. Windows is told about the program only when the
//! user chooses them in the settings.

use crate::{
    app::protocol::{self, Change},
    kit::lang::t,
    settings::window::{note, toggle},
    ui::Rustgram,
};
use futures::channel::mpsc::UnboundedSender;
use gpui::{AnyElement, Context, prelude::*};
use std::{
    collections::HashMap,
    path::Path,
    sync::{OnceLock, mpsc},
    time::Duration,
};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::{IPropertyValue, TypedEventHandler},
    UI::Notifications::{
        ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs, ToastFailedEventArgs,
        ToastNotification, ToastNotificationManager,
    },
    core::{HSTRING, IInspectable, Interface, Ref, Result},
};

/// What Windows calls the program: AppUserModelId
const NAME: &str = "Rustgram.Desktop";
const ANSWER: &str = "answer";
const READ: &str = "read";

/// What the user has done with a notification
#[derive(Debug, PartialEq)]
pub enum Act {
    Open,
    Read,
    Answer(String),
    /// It was closed, or Windows does not want to show it.
    Close,
}

/// What the thread for Windows has to do. The window waits for none of it.
enum Job {
    Show { page: String, tag: String, silent: bool, tell: UnboundedSender<Act> },
    Hide(String),
    /// Everything before it is done.
    Done(mpsc::Sender<()>),
}

fn jobs() -> &'static mpsc::Sender<Job> {
    static JOBS: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    JOBS.get_or_init(|| {
        let (sender, jobs) = mpsc::channel();
        std::thread::spawn(move || {
            let mut shown = HashMap::new();
            for job in jobs {
                match job {
                    Job::Show { page, tag, silent, tell } => match put(&page, &tag, silent, tell.clone()) {
                        Ok(toast) => _ = shown.insert(tag, toast),
                        Err(error) => {
                            eprintln!("notification: {error}");
                            let _ = tell.unbounded_send(Act::Close);
                        }
                    },
                    Job::Hide(tag) => {
                        if let Some(toast) = shown.remove(&tag)
                            && let Err(error) = take(&toast, &tag)
                        {
                            eprintln!("notification: {error}");
                        }
                    }
                    Job::Done(done) => _ = done.send(()),
                }
            }
        });
        sender
    })
}

/// `silent` changes one that is there already. The sound is played by ourselves.
pub fn show(words: &Words, tag: String, silent: bool, tell: UnboundedSender<Act>) {
    let _ = jobs().send(Job::Show { page: markup(words), tag, silent, tell });
}

pub fn hide(tag: String) {
    let _ = jobs().send(Job::Hide(tag));
}

/// Before the program ends: nobody would hear a click on what is left.
pub fn finish() {
    let (done, wait) = mpsc::channel();
    let _ = jobs().send(Job::Done(done));
    let _ = wait.recv_timeout(Duration::from_millis(500));
}

pub struct Words<'a> {
    pub title: &'a str,
    pub author: Option<&'a str>,
    pub text: &'a str,
    pub photo: Option<&'a Path>,
    /// Whether it can be marked as read
    pub reads: bool,
    /// Whether it can be answered as well
    pub answers: bool,
}

/// What Windows has to know about a program that was not installed by its rules
fn known(icon: &str) -> Vec<Change> {
    let key = format!(r"Software\Classes\AppUserModelId\{NAME}");
    [("DisplayName", "Rustgram"), ("IconUri", icon)]
        .map(|(name, value)| Change::Set(key.clone(), name.into(), value.into()))
        .into()
}

fn forgotten() -> Vec<Change> {
    vec![Change::Drop(format!(r"Software\Classes\AppUserModelId\{NAME}"))]
}

/// Words of other people between the signs of the markup. What XML does not
/// allow at all would let the whole notification fail.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    for c in text.chars() {
        match c {
            '&' => plain += "&amp;",
            '<' => plain += "&lt;",
            '>' => plain += "&gt;",
            '"' => plain += "&quot;",
            '\n' | '\t' => plain.push(c),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => plain.push(c),
        }
    }
    plain
}

/// NotificationTemplate
fn markup(words: &Words) -> String {
    let photo = words.photo.map_or(String::new(), |path| {
        let path = plain(&path.display().to_string());
        format!(r#"<image placement="appLogoOverride" hint-crop="circle" src="{path}"/>"#)
    });
    let line = |text: &str| format!("<text>{}</text>", plain(text));
    let author = words.author.map_or(String::new(), line);
    let button = |act, words: &str, more| {
        format!(r#"<action content="{}" arguments="{act}" activationType="background"{more}/>"#, plain(words))
    };
    let answer = words.answers.then(|| {
        let field = plain(t("lng_message_ph"));
        let field = format!(r#"<input id="{ANSWER}" type="text" placeHolderContent="{field}"/>"#);
        field + &button(ANSWER, t("lng_notification_reply"), r#" hint-inputId="answer""#)
    });
    let buttons = words.reads.then(|| {
        format!("<actions>{}{}</actions>", answer.unwrap_or_default(), button(READ, t("own_note_read"), ""))
    });
    format!(
        r#"<toast launch="open"><visual><binding template="ToastGeneric">{photo}{}{author}{}</binding></visual>{}<audio silent="true"/></toast>"#,
        line(words.title),
        line(words.text),
        buttons.unwrap_or_default(),
    )
}

/// Which button it was, and what stands in the field
fn act(button: &str, field: Option<String>) -> Act {
    let answer = field.map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    match (button, answer) {
        (ANSWER, Some(text)) => Act::Answer(text),
        (READ, _) => Act::Read,
        _ => Act::Open,
    }
}

fn clicked(what: &IInspectable) -> Result<Act> {
    let args: ToastActivatedEventArgs = what.cast()?;
    let field = || args.UserInput()?.Lookup(&HSTRING::from(ANSWER))?.cast::<IPropertyValue>()?.GetString();
    let field = field().ok().map(|text| text.to_string());
    Ok(act(&args.Arguments()?.to_string(), field))
}

fn put(page: &str, tag: &str, silent: bool, tell: UnboundedSender<Act>) -> Result<ToastNotification> {
    let text = XmlDocument::new()?;
    text.LoadXml(&HSTRING::from(page))?;
    let toast = ToastNotification::CreateToastNotification(&text)?;
    toast.SetTag(&HSTRING::from(tag))?;
    toast.SetSuppressPopup(silent)?;
    let (click, close, fail) = (tell.clone(), tell.clone(), tell);
    toast.Activated(&TypedEventHandler::new(move |_, what: Ref<IInspectable>| {
        let act = what.as_ref().map_or(Ok(Act::Open), clicked).unwrap_or(Act::Open);
        let _ = click.unbounded_send(act);
        Ok(())
    }))?;
    toast.Dismissed(&TypedEventHandler::new(move |_, why: Ref<ToastDismissedEventArgs>| {
        // Otherwise it has gone to the notification centre, or is hidden by us.
        if why.ok()?.Reason()? == ToastDismissalReason::UserCanceled {
            let _ = close.unbounded_send(Act::Close);
        }
        Ok(())
    }))?;
    toast.Failed(&TypedEventHandler::new(move |_, _: Ref<ToastFailedEventArgs>| {
        let _ = fail.unbounded_send(Act::Close);
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(NAME))?.Show(&toast)?;
    Ok(toast)
}

/// Away from the screen and from the notification centre
fn take(toast: &ToastNotification, tag: &str) -> Result<()> {
    let name = HSTRING::from(NAME);
    let _ = ToastNotificationManager::CreateToastNotifierWithId(&name)?.Hide(toast);
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(&HSTRING::from(tag), &HSTRING::new(), &name)
}

impl Rustgram {
    fn notes_of_windows(&mut self, cx: &mut Context<Self>) {
        let on = !self.layout.place.system;
        // Made-up chats must not change Windows.
        if self.td.is_some() {
            let icon = self.layout.folder().join("notification.png");
            let made = std::fs::write(&icon, include_bytes!("../../assets/app/rustgram.png"));
            let icon = made.map(|_| icon.display().to_string()).unwrap_or_default();
            if let Err(error) = protocol::write(if on { known(&icon) } else { forgotten() }) {
                return self.notify_user(format!("{}: {}", t("own_links_failed"), error.message()), cx);
            }
        }
        self.toaster.all.clear(cx);
        self.change_layout(|layout| layout.place.system = on, cx);
    }

    /// The rows of the settings about it
    pub fn system_notes_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            toggle("system-notes", t("lng_settings_use_native_notifications"), self.layout.place.system)
                .on_click(cx.listener(|this, _, _, cx| this.notes_of_windows(cx)))
                .into_any_element(),
            note(t("own_system_notes_about")).into_any_element(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows reads the markup here, and shows nothing.
    #[test]
    fn windows_understands_the_markup() {
        let path = Path::new(r"C:\Users\R&D\face.jpg");
        let words = Words {
            title: "R&D <b>",
            author: Some("\"Лена\""),
            text: "a\u{1}\u{ffff} & </text><action/>\nb 😀",
            photo: Some(path),
            reads: true,
            answers: true,
        };
        let page = XmlDocument::new().unwrap();
        page.LoadXml(&HSTRING::from(markup(&words))).unwrap();
        let texts = page.GetElementsByTagName(&HSTRING::from("text")).unwrap();
        let text = |at| texts.Item(at).unwrap().InnerText().unwrap().to_string();
        assert_eq!([text(0), text(1)], ["R&D <b>", "\"Лена\""]);
        assert_eq!(text(2).replace('\r', ""), "a & </text><action/>\nb 😀");
        // Nobody adds a button with words.
        assert_eq!(page.GetElementsByTagName(&HSTRING::from("action")).unwrap().Length().unwrap(), 2);
        let read = markup(&Words { answers: false, ..words });
        assert!(!read.contains("<input") && read.matches("<action ").count() == 1);
        let bare = markup(&Words { author: None, photo: None, reads: false, answers: false, ..words });
        assert!(!bare.contains("<image") && !bare.contains("<action") && bare.contains("silent"));
    }

    #[test]
    fn a_click_says_what_is_wanted() {
        assert_eq!(act(ANSWER, Some(" привет ".into())), Act::Answer("привет".into()));
        assert_eq!(act(ANSWER, Some("  ".into())), Act::Open);
        assert_eq!(act(READ, Some("draft".into())), Act::Read);
        assert_eq!(act("open", None), Act::Open);
    }

    #[test]
    fn windows_is_told_only_about_this_program() {
        let key = |change: &Change| match change {
            Change::Set(key, ..) | Change::Forget(key, _) | Change::Drop(key) | Change::Tidy(key) => key.clone(),
        };
        let all: Vec<_> = known(r"C:\a.png").iter().chain(&forgotten()).map(key).collect();
        assert_eq!(all, vec![r"Software\Classes\AppUserModelId\Rustgram.Desktop"; 3]);
    }
}
