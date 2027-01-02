//! What plays, told to Windows: the panel over its loudness and the lock
//! screen show it, and their buttons and the media keys of the keyboard come
//! back from there (system_media_controls_manager.cpp).

use crate::{
    app::{keys::Command, taskbar},
    media::player::Track,
    media::player_bar::{found_track, voice_date},
    telegram::model::{CardKind, Message},
    ui::Rustgram,
};
use futures::{StreamExt, channel::mpsc};
use gpui::{App, Context, EntityId, WeakEntity};
use std::{
    cell::RefCell,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
    },
    Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference},
    Win32::{
        System::WinRT::{CreateRandomAccessStreamOnFile, ISystemMediaTransportControlsInterop},
        UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WS_POPUP},
    },
    core::{HSTRING, PCWSTR, factory, w},
};

/// How often what is shown is compared with what plays while nothing happens
const LOOK: Duration = Duration::from_millis(500);

/// What Windows shows
#[derive(Clone, Default, PartialEq, Debug)]
struct Shown {
    title: String,
    artist: String,
    cover: Option<PathBuf>,
    film: bool,
    paused: bool,
    /// Whether there is something before it and after it
    steps: [bool; 2],
}

#[derive(Default)]
struct Panel {
    controls: Option<SystemMediaTransportControls>,
    /// Windows has been asked for them, whether it gave them or not.
    asked: bool,
    shown: Option<Shown>,
    looked: Option<Instant>,
    /// The account that plays, or was the last one to play
    owner: Option<WeakEntity<Rustgram>>,
}

/// Whether an account may change what the controls show: whoever plays may,
/// and only who has played last may say that nothing does any more.
fn may_tell(owner: Option<EntityId>, account: EntityId, plays: bool) -> bool {
    plays || owner == Some(account)
}

thread_local! {
    static PANEL: RefCell<Panel> = RefCell::default();
}

/// The controls of a window of their own, which is never shown: Windows wants
/// one, and it stays while the program runs. `press` hears of the buttons, on
/// a thread of Windows.
fn open(press: impl Fn(Command) + Send + 'static) -> windows::core::Result<SystemMediaTransportControls> {
    // SAFETY: a plain window of a class of Windows, on the thread that has the messages.
    let controls: SystemMediaTransportControls = unsafe {
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("Rustgram"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )?;
        factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?.GetForWindow(window)?
    };
    controls.ButtonPressed(&TypedEventHandler::new(move |_, pressed: windows::core::Ref<Pressed>| {
        if let Some(command) = pressed.ok()?.Button().ok().and_then(command) {
            press(command);
        }
        Ok(())
    }))?;
    Ok(controls)
}

fn command(button: Button) -> Option<Command> {
    Some(match button {
        Button::Play => Command::MediaPlay,
        Button::Pause => Command::MediaPause,
        Button::Stop => Command::MediaStop,
        Button::Next => Command::MediaNext,
        Button::Previous => Command::MediaPrevious,
        _ => return None,
    })
}

/// A picture as Windows reads it: it stays open while it is shown.
fn picture(path: &Path) -> windows::core::Result<RandomAccessStreamReference> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path ends with a zero; zero asks for reading only.
    let stream: IRandomAccessStream = unsafe { CreateRandomAccessStreamOnFile(PCWSTR(wide.as_ptr()), 0)? };
    RandomAccessStreamReference::CreateFromStream(&stream)
}

/// Gives the controls everything but their place on the screen.
fn describe(controls: &SystemMediaTransportControls, shown: &Shown) -> windows::core::Result<()> {
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    controls.SetIsStopEnabled(true)?;
    controls.SetIsPreviousEnabled(shown.steps[0])?;
    controls.SetIsNextEnabled(shown.steps[1])?;
    controls.SetPlaybackStatus(if shown.paused { MediaPlaybackStatus::Paused } else { MediaPlaybackStatus::Playing })?;
    let display = controls.DisplayUpdater()?;
    display.ClearAll()?;
    let (title, artist) = (HSTRING::from(&shown.title), HSTRING::from(&shown.artist));
    if shown.film {
        display.SetType(MediaPlaybackType::Video)?;
        display.VideoProperties()?.SetTitle(&title)?;
        display.VideoProperties()?.SetSubtitle(&artist)?;
    } else {
        display.SetType(MediaPlaybackType::Music)?;
        display.MusicProperties()?.SetTitle(&title)?;
        display.MusicProperties()?.SetArtist(&artist)?;
    }
    if let Some(cover) = &shown.cover {
        // Without its picture it is shown all the same.
        match picture(cover) {
            Ok(cover) => display.SetThumbnail(&cover)?,
            Err(error) => eprintln!("system media: {error}"),
        }
    }
    display.Update()
}

/// A button of Windows for whoever plays. The controls outlive the account
/// that has asked for them.
pub fn press(command: Command, cx: &mut App) {
    if let Some(owner) = PANEL.with_borrow(|panel| panel.owner.clone()) {
        let _ = owner.update(cx, |this, cx| this.run_player(command, cx));
    }
}

impl Rustgram {
    /// Tells Windows what plays, if that has changed. `at_once` is for what
    /// has just begun, stopped or paused; the rest is looked at now and then.
    pub(super) fn system_media(&mut self, at_once: bool, cx: &mut Context<Self>) {
        // A hidden check has nothing to show to the user.
        if crate::app::hidden::on() {
            return;
        }
        let now = Instant::now();
        let early = PANEL.with_borrow(|panel| panel.looked.is_some_and(|looked| now - looked < LOOK));
        if early && !at_once {
            return;
        }
        // Behind the passcode nobody is told what plays (syncPlayerStateToControls).
        let shown = if crate::app::lock::on() { None } else { self.system_media_shown() };
        PANEL.with_borrow_mut(|panel| {
            panel.looked = Some(now);
            if !may_tell(panel.owner.as_ref().map(|owner| owner.entity_id()), cx.entity_id(), shown.is_some()) {
                return;
            }
            panel.owner = Some(cx.weak_entity());
            taskbar::tell(shown.as_ref().map(|shown| taskbar::Plays { paused: shown.paused, steps: shown.steps }));
            if panel.shown == shown {
                return;
            }
            if !std::mem::replace(&mut panel.asked, true) {
                let (sender, mut presses) = mpsc::unbounded();
                let controls = open(move |command| drop(sender.unbounded_send(command)));
                panel.controls = controls.map_err(|error| eprintln!("system media: {error}")).ok();
                cx.spawn(async move |_, cx| {
                    while let Some(command) = presses.next().await {
                        cx.update(|cx| press(command, cx));
                    }
                })
                .detach();
            }
            let Some(controls) = &panel.controls else { return };
            let done = match &shown {
                Some(shown) => describe(controls, shown).and_then(|_| controls.SetIsEnabled(true)),
                None => controls.SetIsEnabled(false).and_then(|_| controls.DisplayUpdater()?.ClearAll()),
            };
            if let Err(error) = done {
                eprintln!("system media: {error}");
            }
            panel.shown = shown;
        });
    }

    fn system_media_shown(&self) -> Option<Shown> {
        let playing = self.playing.borrow();
        let player = playing.as_ref()?;
        let track = &player.track;
        let (title, artist) = match track.title.split_once(" – ").filter(|_| track.song) {
            Some((performer, title)) => (title.to_string(), performer.to_string()),
            // FormatVoiceName: who sent it, and when
            None if !track.song && !track.film => (voice_date(track.date), track.title.clone()),
            None => (track.title.clone(), String::new()),
        };
        let steps = match (track.film, &self.viewer) {
            (true, Some(viewer)) => viewer.neighbours(),
            (true, None) => [false; 2],
            (false, _) => [-1, 1].map(|step| self.player_step(track, step, false).is_some()),
        };
        Some(Shown {
            title: if title.is_empty() { "Rustgram".into() } else { title },
            artist,
            cover: self.system_media_cover(track),
            film: track.film,
            paused: player.state.paused || player.state.ended,
            steps,
        })
    }

    /// The cover of a song, the picture of a film, or that of who speaks
    fn system_media_cover(&self, track: &Track) -> Option<PathBuf> {
        let chat = self.chat(track.chat)?;
        let found = chat.messages.iter().find(|message| message.id == track.message).cloned();
        let message: Message = found.or_else(|| found_track((self.client(), track.chat), track.message))?;
        let file = |id: i32| self.files.get(&id).cloned();
        if track.film {
            return file(message.media.as_ref()?.file);
        }
        if let Some(CardKind::Song { cover, .. }) = message.card.as_ref().map(|card| &card.kind) {
            return file((*cover)?);
        }
        let sender = self.people.get(&message.sender_id).filter(|_| !message.out);
        sender.and_then(|person| file(person.photo)).or_else(|| chat.photo.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_belong_to_the_account_that_plays() {
        let [one, other] = [1, 2].map(EntityId::from);
        assert!(may_tell(None, one, true) && !may_tell(None, one, false));
        assert!(may_tell(Some(one), other, true) && may_tell(Some(one), one, false));
        // The account that has been left does not switch off what the other one plays.
        assert!(!may_tell(Some(other), one, false));
    }

    #[test]
    fn windows_takes_what_plays_and_its_picture() {
        // Nothing of it is seen: the controls are never switched on.
        let controls = open(|_| {}).unwrap();
        let cover = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons/menu_download.png");
        let song = Shown {
            title: "Первый снег".into(),
            artist: "Северный ветер".into(),
            cover: Some(cover),
            paused: true,
            steps: [false, true],
            ..Shown::default()
        };
        describe(&controls, &song).unwrap();
        let display = controls.DisplayUpdater().unwrap();
        let music = display.MusicProperties().unwrap();
        assert_eq!((music.Title().unwrap(), music.Artist().unwrap()), ("Первый снег".into(), "Северный ветер".into()));
        assert!(display.Thumbnail().is_ok());
        assert_eq!(controls.PlaybackStatus().unwrap(), MediaPlaybackStatus::Paused);
        assert!(controls.IsNextEnabled().unwrap() && !controls.IsPreviousEnabled().unwrap());
        // A film without a picture that can be read, after the song
        let film = Shown { title: "Аня".into(), cover: Some("none.jpg".into()), film: true, ..Shown::default() };
        describe(&controls, &film).unwrap();
        assert_eq!(display.VideoProperties().unwrap().Title().unwrap(), "Аня");
        assert_eq!(controls.PlaybackStatus().unwrap(), MediaPlaybackStatus::Playing);
        assert!(!controls.IsEnabled().unwrap() || controls.SetIsEnabled(false).is_ok());
        assert_eq!(command(Button::Next), Some(Command::MediaNext));
        assert_eq!(command(Button::Record), None);
    }
}
