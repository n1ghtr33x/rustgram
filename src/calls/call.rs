//! Voice calls: what the user sees of them, and what Telegram has to know. The
//! sound itself is in `call_helper`.

use crate::kit::lang::{say, t, word};
use crate::{
    calls::call_helper::{FLAG, LAYERS, VERSIONS},
    calls::call_sound::Running,
    calls::call_video::{Event, Picture, read_event, show},
    calls::call_view::Films,
    kit::emoji, app::hidden,
    kit::icons::icon,
    telegram::model,
    kit::boxes::Dialog,
    telegram::model::{CardKind, Message},
    kit::theme::c,
    ui::{RowContext, Rustgram},
};
use anyhow::{Context as _, Result};
use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    Context, Div, FontWeight, RenderImage, SharedString, Stateful, Window, div, prelude::*, px,
};
use serde_json::{Value, json};
use std::{
    io::{BufReader, Write as _},
    os::windows::process::CommandExt as _,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, PoisonError, atomic::AtomicI32},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{self, CallDiscardReason, CallServerType, CallState},
    functions, types,
};
use windows::{
    Win32::Media::Multimedia::mciSendStringW,
    Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, EXECUTION_STATE, SetThreadExecutionState,
    },
    core::HSTRING,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// The panel is open, but nobody is being called yet.
    Ready,
    Asking,
    Ringing,
    Incoming,
    Keys,
    Connecting,
    Talking,
    Ended(String),
}

pub struct Call {
    /// Zero until Telegram has given one
    id: i32,
    pub user: i64,
    out: bool,
    /// Whether it was started as a video call
    pub video: bool,
    pub stage: Stage,
    pub emojis: Vec<String>,
    since: Option<Instant>,
    pub muted: bool,
    /// Only the strip is shown, so that the chats can be used.
    pub small: bool,
    pub helper: Option<Helper>,
    /// What the other side sees: a camera, a screen or a window
    pub showing: Option<String>,
    /// Whether the other side shows something
    pub theirs: bool,
    pub films: Arc<Films>,
    /// The newest pictures: theirs and the own one
    pub shown: [Option<Arc<RenderImage>>; 2],
    /// What the other side has sent before the helper was there
    early: Vec<String>,
    tune: Option<Tune>,
    /// Whether the other side has turned its microphone off
    pub hushed: bool,
    awake: Option<Awake>,
    /// The bot of a made-up call must not be confused with a later one.
    pub number: u64,
    /// Whether others can be asked in: conferenceSupported
    pub grows: bool,
    /// Where the own picture is
    pub spot: crate::calls::call_view::Spot,
}

pub struct Helper {
    process: Child,
    input: Arc<Mutex<ChildStdin>>,
}

/// The client and the number of a call by link, which is zero until it is known
pub type Secrets = (i32, Arc<AtomicI32>);

impl Helper {
    pub fn start(sender: mpsc::UnboundedSender<Value>, films: Arc<Films>) -> Result<Self> {
        Self::start_sealed(sender, films, None)
    }

    pub fn start_sealed(
        sender: mpsc::UnboundedSender<Value>,
        films: Arc<Films>,
        secrets: Option<Secrets>,
    ) -> Result<Self> {
        let mut process = Command::new(std::env::current_exe()?)
            .arg(FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        let input = Arc::new(Mutex::new(process.stdin.take().context("no input")?));
        let output = process.stdout.take().context("no output")?;
        let secrets = secrets
            .map(|(client, room)| crate::calls::link_call::keep_secrets(client, room, input.clone()));
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            while let Ok(Some(event)) = read_event(&mut output) {
                let message = match event {
                    Event::Message(mut message) if message.get("secret").is_some() => {
                        if let Some(secrets) = &secrets {
                            let _ = secrets.unbounded_send(message["secret"].take());
                        }
                        continue;
                    }
                    Event::Message(message) => message,
                    Event::Picture(name, picture) => {
                        if !films.put(&name, &picture) {
                            continue;
                        }
                        json!({ "seen": true })
                    }
                };
                if sender.unbounded_send(message).is_err() {
                    return;
                }
            }
            let _ = sender.unbounded_send(json!({ "state": "failed" }));
        });
        Ok(Self { process, input })
    }

    pub fn send(&mut self, message: Value) {
        let mut input = self.input.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = writeln!(input, "{message}").and_then(|()| input.flush());
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// While it is there, the computer does not fall asleep and the screen stays
/// on: togglePowerSaveBlocker. There is only one call at a time.
pub struct Awake(());

impl Awake {
    pub fn start() -> Option<Self> {
        (!hidden::on()).then(|| stay_awake(true))?;
        Some(Self(()))
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        stay_awake(false);
    }
}

/// Windows remembers this for the thread and forgets it with the thread; no
/// setting is changed. Returns what was asked for before.
fn stay_awake(on: bool) -> EXECUTION_STATE {
    let screen = if on { ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { EXECUTION_STATE(0) };
    // SAFETY: a plain call with known flags.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | screen) }
}

/// A file of assets/sounds, and the pause before it sounds again
macro_rules! tune {
    ($name:literal, $again:expr) => {
        Tune::play($name, include_bytes!(concat!("../../assets/sounds/", $name, ".mp3")), $again)
    };
}
pub(crate) use tune;

/// One of Telegram's sounds for calls. One that repeats stops when dropped.
pub struct Tune(#[allow(dead_code)] Sender<()>);

impl Tune {
    /// Somebody calls.
    pub fn ring() -> Option<Self> {
        tune!("call_incoming", Some(0))
    }

    /// It sounds again after so many milliseconds, or once.
    pub fn play(name: &'static str, bytes: &'static [u8], again: Option<u64>) -> Option<Self> {
        if std::env::var_os("RUSTGRAM_MUTE").is_some_and(|value| value == "1") {
            return None;
        }
        let (sender, stop) = channel();
        std::thread::spawn(move || play_tune(name, bytes, again, &stop));
        Some(Self(sender))
    }
}

fn play_tune(name: &str, bytes: &[u8], again: Option<u64>, stop: &Receiver<()>) {
    let ask = |command: &str| {
        let mut answer = [0u16; 32];
        // SAFETY: the answer has room for what is asked here.
        let code = unsafe { mciSendStringW(&HSTRING::from(command), Some(&mut answer), None) };
        let end = answer.iter().position(|ch| *ch == 0).unwrap_or(0);
        (code == 0).then(|| String::from_utf16_lossy(&answer[..end]))
    };
    let path = std::env::temp_dir().join(format!("rustgram-{name}.mp3"));
    if !std::fs::metadata(&path).is_ok_and(|file| file.len() == bytes.len() as u64)
        && std::fs::write(&path, bytes).is_err()
    {
        return;
    }
    // Each has a name of its own: one may begin while another ends.
    if ask(&format!("open \"{}\" type mpegvideo alias {name}", path.display())).is_none() {
        return;
    }
    let start = format!("play {name} from 0");
    let mut playing = ask(&start);
    while playing.is_some() {
        match stop.recv_timeout(Duration::from_millis(60)) {
            Err(RecvTimeoutError::Timeout) => {}
            // A short sound is played to its end.
            _ if again.is_none() => std::thread::sleep(Duration::from_millis(60)),
            _ => break,
        }
        if ask(&format!("status {name} mode")).is_none_or(|mode| mode == "stopped") {
            let goes_on = again.is_some_and(|rest| {
                let stopped = stop.recv_timeout(Duration::from_millis(rest));
                stopped == Err(RecvTimeoutError::Timeout)
            });
            playing = if goes_on { ask(&start) } else { None };
        }
    }
    ask(&format!("close {name}"));
}

/// GetPermissionStatus: whether Windows keeps the microphone from programs.
/// Its setting is only read.
fn is_microphone_shut() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    // A made-up call has a made-up answer.
    if std::env::args().any(|arg| arg == "--call=deaf") {
        return true;
    }
    let store = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    // For all programs, and for those that are not from the store
    [store.to_string(), format!(r"{store}\NonPackaged")].iter().any(|key| {
        let mut text = [0u16; 16];
        let mut size = size_of_val(&text) as u32;
        let to = Some(text.as_mut_ptr().cast());
        let (key, name) = (HSTRING::from(key), HSTRING::from("Value"));
        // SAFETY: the size is that of the buffer.
        let found =
            unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, to, Some(&mut size)) };
        found.is_ok() && String::from_utf16_lossy(&text).starts_with("Deny")
    })
}

fn protocol() -> types::CallProtocol {
    types::CallProtocol {
        udp_p2p: true,
        udp_reflector: true,
        min_layer: LAYERS.0,
        max_layer: LAYERS.1,
        library_versions: VERSIONS.map(String::from).to_vec(),
    }
}

/// Telegram takes the first version of the list, but the library would take the
/// newest one. With different ones nobody hears the other.
fn version(ready: &types::CallStateReady) -> Option<&str> {
    let first = ready.protocol.library_versions.first()?;
    VERSIONS.contains(&first.as_str()).then_some(first)
}

/// What the helper needs to connect.
fn start_message(ready: &types::CallStateReady, out: bool) -> Value {
    let server = |server: &types::CallServer| {
        let mut made = json!({
            "id": server.id,
            "ipv4": server.ip_address,
            "ipv6": server.ipv6_address,
            "port": server.port,
        });
        match &server.r#type {
            CallServerType::TelegramReflector(relay) => {
                made["turn"] = json!(true);
                made["tcp"] = json!(relay.is_tcp);
                made["tag"] = json!(relay.peer_tag);
            }
            CallServerType::Webrtc(web) => {
                made["turn"] = json!(web.supports_turn);
                made["stun"] = json!(web.supports_stun);
                made["username"] = json!(web.username);
                made["password"] = json!(web.password);
            }
        }
        made
    };
    json!({ "start": {
        "out": out,
        "key": ready.encryption_key,
        "servers": ready.servers.iter().map(server).collect::<Vec<_>>(),
        "versions": version(ready).into_iter().collect::<Vec<_>>(),
        "direct": ready.allow_p2p,
        "extra": ready.custom_parameters,
    }})
}

/// Whether the panel stays after these last words, to call once more
pub fn may_redial(text: &str) -> bool {
    [t(BUSY), t("own_no_answer"), t(LOST)].contains(&text) || text.starts_with(t(FAILED))
}

const BUSY: &str = "own_busy";
const LOST: &str = "own_the_connection_was_lost";
const FAILED: &str = "own_the_call_failed";

fn end_text(reason: &CallDiscardReason, out: bool) -> &'static str {
    match reason {
        CallDiscardReason::Missed if out => t("own_no_answer"),
        CallDiscardReason::Missed => t("lng_call_missed"),
        CallDiscardReason::Declined if out => t("own_busy"),
        CallDiscardReason::Declined => t("own_the_call_was_declined"),
        CallDiscardReason::Disconnected => t("own_the_connection_was_lost"),
        _ => t("lng_call_ended_title"),
    }
}

/// A call among the messages.
pub fn note(call: &types::MessageCall, out: bool) -> CardKind {
    let missed = call.discard_reason == CallDiscardReason::Missed;
    let declined = call.discard_reason == CallDiscardReason::Declined;
    let what = match (out, missed, declined) {
        (true, true, _) => t("own_canceled"),
        (true, ..) => t("own_outgoing"),
        (false, true, _) => t("own_missed"),
        (false, _, true) => t("own_declined"),
        _ => t("own_incoming"),
    };
    let title = format!("{what} {}", if call.is_video { t("own_video_call") } else { t("own_call") });
    let lost = missed || declined;
    CardKind::Call {
        title,
        video: call.is_video,
        lost,
        seconds: if lost { 0 } else { call.duration },
        group: false,
    }
}

/// A call by link that somebody was asked into
pub fn group_note(call: &types::MessageGroupCall) -> CardKind {
    CardKind::Call {
        title: if call.is_active { t("own_a_group_call_is") } else { t("lng_confcall_join_title") }.into(),
        video: call.is_video,
        lost: call.was_missed,
        seconds: call.duration,
        group: true,
    }
}

fn length(seconds: i32) -> String {
    match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} {}", word(s, "own_word_seconds")),
        (m, 0) => format!("{m} {}", word(m, "own_word_minutes")),
        (m, s) => say("own_min_sec", &[("m", &m), ("s", &s)]),
    }
}

/// historyCallWidth without the padding of the bubble
pub const NOTE: f32 = 240. - 22.;

/// The inside of the bubble of a call. A click calls again.
pub fn note_row(message: &Message, kind: &CardKind, out: bool, context: &RowContext) -> Option<Stateful<Div>> {
    let CardKind::Call { title, video, lost, seconds, group } = kind else { return None };
    let scale = context.scale;
    let pick = |incoming, outgoing| c(if out { outgoing } else { incoming });
    let arrow = match (lost, out) {
        (true, _) => c("historyCallArrowMissedInFg"),
        _ => pick("historyCallArrowInFg", "historyCallArrowOutFg"),
    };
    let mut status = model::clock(message.date);
    if *seconds > 0 {
        status = format!("{status}, {}", length(*seconds));
    }
    let (user, view) = (context.chat, context.view.clone());
    let choosing = context.chosen.is_some();
    // The numbers of historyCall* count from the edge of the bubble (11, 8).
    Some(
        div()
            .id(("call-note", message.id as u64))
            .relative()
            .flex_none()
            .h(px(56. - 16.))
            .when(!choosing, |el| {
                let (id, group) = (message.id, *group);
                el.cursor_pointer().on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| match group {
                        true => this.ask_call_of(user, id, window, cx),
                        false => this.open_call(user, cx),
                    });
                })
            })
            .child(
                div()
                    .absolute()
                    .left(px(5.))
                    .top(px(1.))
                    .right(px(34.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.clone()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(4.))
                    .top(px(21.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(icon(if out { "calls_call_arrow_out" } else { "calls_call_arrow_in" }, arrow, scale))
                    .child(div().text_color(pick("mediaInFg", "mediaOutFg")).child(status)),
            )
            .child(
                div().absolute().right(px(1.)).top(px(2.)).child(icon(
                    if *video { "calls_call_camera_active" } else { "calls_call_answer" },
                    pick("msgFileInBg", "msgFileOutBg"),
                    scale,
                )),
            ),
    )
}

/// Pairs of an id and a name; the device of Windows comes first, without an id.
#[derive(Clone, Default)]
pub struct Devices {
    microphones: Vec<(String, String)>,
    speakers: Vec<(String, String)>,
    cameras: Vec<(String, String)>,
    /// How loud the microphone is now, from 0 to 1
    level: f32,
}

fn devices(list: &Value) -> Devices {
    let read = |name: &str| {
        let list = list[name].as_array().cloned().unwrap_or_default();
        list.into_iter().filter_map(|pair| serde_json::from_value(pair).ok()).collect()
    };
    Devices { microphones: read("microphones"), speakers: read("speakers"), ..Devices::default() }
}

impl Rustgram {
    /// Opens the box for choosing the microphone and the speakers.
    pub fn ask_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        self.devices = None;
        self.ask(Dialog::Devices, window, cx);
        let (sender, mut events) = mpsc::unbounded();
        let mut helper = match Helper::start(sender, Default::default()) {
            Ok(helper) => helper,
            Err(error) => {
                self.notify_user(say("own_could_not_find_the", &[("error", &error)]), cx);
                return;
            }
        };
        helper.send(json!({ "list": true }));
        let cameras = cx.background_spawn(async { crate::media::record::cameras() });
        cx.spawn_in(window, async move |this, cx| {
            let answer = events.next().await.unwrap_or_default();
            let mut cameras = cameras.await;
            if !cameras.is_empty() {
                cameras.insert(0, (String::new(), String::new()));
            }
            let demo = this.update(cx, |this, cx| {
                this.devices = Some(Devices { cameras, ..devices(&answer["devices"]) });
                cx.notify();
                this.td.is_none()
            });
            let Ok(demo) = demo else { return };
            // MicTester: the microphone is only open while the box is.
            let mut open = None::<Option<String>>;
            // AddCameraSubsection: so is the camera, and not while a call has it.
            let mut film = None::<(String, tokio::sync::mpsc::Receiver<Picture>, Running)>;
            for step in 0.. {
                let wanted = this.update_in(cx, |this, window, _| {
                    let shown = matches!(this.dialog, Some(Dialog::Devices));
                    // Nobody looks at it from the tray or from behind the passcode.
                    if shown && (crate::app::lock::on() || !crate::app::tray::is_visible(window)) {
                        this.drop_boxes();
                        return None;
                    }
                    let any = this.devices.as_ref().is_some_and(|devices| !devices.cameras.is_empty());
                    let camera = (any && !this.in_call()).then(|| this.camera());
                    shown.then(|| (this.layout.microphone.clone(), camera))
                });
                let Ok(Some((microphone, camera))) = wanted else { break };
                if film.as_ref().map(|(name, ..)| name) != camera.as_ref().filter(|_| !demo) {
                    // The old one is closed before the new one opens.
                    drop(film.take());
                    film = camera.clone().filter(|_| !demo).map(|camera| {
                        let (sender, pictures) = tokio::sync::mpsc::channel(2);
                        let running = show(&camera, sender, || {});
                        (camera, pictures, running)
                    });
                }
                let mut picture = demo.then(|| Picture::sample((320, 180), step));
                while let Some(next) = film.as_mut().and_then(|(_, pictures, _)| pictures.try_recv().ok()) {
                    picture = Some(next);
                }
                let picture = picture.filter(|_| camera.is_some());
                if let Some(picture) = picture {
                    let small = if picture.width > 640 { picture.half() } else { picture };
                    let image = cx.background_spawn(async move { small.image(true) }).await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(old) = this.calling.camera.replace(image) {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                    });
                } else if camera.is_none() {
                    let _ = this.update(cx, |this, cx| this.drop_camera(cx));
                }
                if !demo && open.as_ref() != Some(&microphone) {
                    helper.send(json!({ "listen": { "microphone": microphone } }));
                    open = Some(microphone);
                }
                // kLevelMeterUpdateInterval is 100; the picture has to move.
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let mut level = demo.then(|| (step as f32 * 0.16).sin().abs() * 0.8);
                while let Ok(event) = events.try_recv() {
                    level = event["levels"]["0"].as_f64().map(|level| level as f32).or(level);
                }
                let _ = this.update(cx, |this, cx| {
                    if let (Some(level), Some(devices)) = (level, &mut this.devices) {
                        devices.level = level;
                        cx.notify();
                    }
                });
            }
            drop(helper);
            drop(film);
            let _ = this.update(cx, |this, cx| {
                this.calling.records = None;
                this.drop_camera(cx)
            });
        })
        .detach();
    }

    fn drop_camera(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.calling.camera.take() {
            cx.drop_image(old, None);
            cx.notify();
        }
    }

    fn choose_device(&mut self, what: &'static str, id: String, cx: &mut Context<Self>) {
        let id = Some(id).filter(|id| !id.is_empty());
        if what == "camera" {
            self.layout.camera = id;
            self.layout.save();
            let showing = self.call.as_ref().and_then(|call| call.showing.as_deref());
            if showing.is_some_and(|source| source.starts_with(crate::calls::call_video::CAMERAS)) {
                let camera = self.camera();
                self.show_in_call(Some(camera), cx);
            }
            if self.group.as_ref().is_some_and(|group| group.showing.is_some()) {
                let camera = self.camera();
                self.show_in_room(Some(camera), cx);
            }
            cx.notify();
            return;
        }
        match what {
            "microphone" => self.layout.microphone = id,
            "speaker" => self.layout.speaker = id,
            "call-microphone" => self.layout.calls.microphone = id,
            _ => self.layout.calls.speaker = id,
        }
        self.layout.save();
        self.layout.share_microphone();
        self.keep_calls(cx);
        self.tell_devices(what.ends_with("microphone"), cx);
    }

    /// A call that is going on changes at once.
    fn tell_devices(&mut self, microphone: bool, cx: &mut Context<Self>) {
        let devices = self.call_devices();
        let chosen = match microphone {
            true => json!({ "devices": { "microphone": devices.0 } }),
            false => json!({ "devices": { "speaker": devices.1 } }),
        };
        if let Some(muted) = self.group.as_ref().map(|group| group.muted) {
            self.tell_room(chosen.clone());
            self.tell_room(json!({ "mute": muted }));
        }
        if let Some(call) = &mut self.call
            && let Some(helper) = &mut call.helper
        {
            helper.send(chosen);
            if call.muted {
                helper.send(json!({ "mute": true }));
            }
        }
        cx.notify();
    }

    pub fn devices_box(&self, cx: &mut Context<Self>) -> Div {
        let Some(devices) = &self.devices else {
            return div().text_color(c("windowSubTextFg")).child(t("own_looking_for_devices"));
        };
        let part = |head: &'static str, what: &'static str, list: &[(String, String)], chosen: &Option<String>| {
            // An unplugged device gives way to the one of Windows.
            let chosen = chosen.as_ref().filter(|id| list.iter().any(|(own, _)| own == *id));
            let chosen = chosen.cloned().unwrap_or_default();
            let rows: Vec<_> = list
                .iter()
                .enumerate()
                .map(|(i, (id, name))| {
                    let on = *id == chosen;
                    let picked = id.clone();
                    let label = match (id.is_empty(), what) {
                        (true, "camera") => t("own_the_first_one_that").into(),
                        (true, _) => say("own_as_in_windows", &[("name", &name)]),
                        _ => name.clone(),
                    };
                    div()
                        .id((what, i))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(30.))
                        .cursor_pointer()
                        .child(
                            div()
                                .flex_none()
                                .size(px(18.))
                                .rounded_full()
                                .border_2()
                                .border_color(c(if on { "windowBgActive" } else { "checkboxFg" }))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(on, |el| {
                                    el.child(
                                        div().size(px(8.)).rounded_full().bg(c("windowBgActive")),
                                    )
                                }),
                        )
                        .child(div().min_w_0().truncate().child(label))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose_device(what, picked.clone(), cx)
                        }))
                })
                .collect();
            div()
                .pb(px(10.))
                .child(
                    div()
                        .pb(px(4.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowActiveTextFg"))
                        .child(head),
                )
                .when(rows.is_empty(), |el| {
                    el.child(div().text_color(c("windowSubTextFg")).child(t("own_nothing_found")))
                })
                .children(rows)
        };
        let microphones =
            part(t("lng_group_call_microphone"), "microphone", &devices.microphones, &self.layout.microphone);
        let speakers = part(t("lng_group_call_speakers"), "speaker", &devices.speakers, &self.layout.speaker);
        // BuildCallDevicesSection
        let own = &self.layout.calls;
        let apart = own.apart.then(|| {
            div()
                .child(part(t("lng_group_call_speakers"), "call-speaker", &devices.speakers, &own.speaker))
                .child(part(t("lng_group_call_microphone"), "call-microphone", &devices.microphones, &own.microphone))
        });
        let same = crate::settings::window::toggle("call-devices-same", t("lng_settings_devices_calls_same"), !own.apart)
            .mx(px(-22.))
            .on_click(cx.listener(|this, _, _, cx| {
                // They begin as those that were used so far.
                let (microphone, speaker) = this.call_devices();
                let own = &mut this.layout.calls;
                (own.apart, own.microphone, own.speaker) = (!own.apart, microphone, speaker);
                this.keep_calls(cx);
                this.tell_devices(true, cx);
                this.tell_devices(false, cx);
            }));
        let calls = div()
            .pb(px(10.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowActiveTextFg"))
                    .child(t("lng_settings_devices_calls")),
            )
            .child(same)
            .children(apart)
            .child(self.talk_rows(cx));
        let film = self.calling.camera.as_ref().map(|image| {
            let size = image.size(0);
            let shape = size.width.0 as f32 / size.height.0.max(1) as f32;
            // As wide as the box, and not higher than 4 by 3
            let height = (272. / shape).min(204.);
            let picture = crate::calls::call_view::whole(image.clone()).rounded(px(8.));
            div().relative().h(px(height)).mb(px(10.)).rounded(px(8.)).overflow_hidden().bg(gpui::black()).child(picture)
        });
        let system = crate::settings::window::row("sound-of-windows", t("lng_settings_call_open_system_prefs"), String::new())
            .mx(px(-22.))
            .on_click(cx.listener(|this, _, _, cx| {
                // OpenSystemSettings. A hidden check opens nothing of Windows.
                if !hidden::on() && Command::new("control.exe").arg("mmsys.cpl").spawn().is_err() {
                    this.notify_user(t("lng_linux_no_audio_prefs").into(), cx);
                }
            }));
        let cameras = part(t("lng_attach_camera"), "camera", &devices.cameras, &self.layout.camera);
        // defaultLevelMeter: 44 lines, 3 wide, 18 high
        let lines = (0..44).map(|at| {
            let on = at as f32 / 44. < devices.level;
            let color = c(if on { "mediaPlayerActiveFg" } else { "mediaPlayerInactiveFg" });
            div().flex_none().w(px(3.)).h(px(18.)).rounded(px(1.5)).bg(color)
        });
        let meter = div().pb(px(20.)).flex().justify_between().children(lines);
        let clean = |id, label, on, change: fn(&mut crate::app::layout::Layout)| {
            crate::settings::window::toggle(id, label, on).mx(px(-22.)).on_click(cx.listener(
                move |this, _, _, cx| {
                    change(&mut this.layout);
                    this.layout.save();
                    let message = json!({ "clean": this.layout.clean() });
                    this.tell_room(message.clone());
                    if let Some(helper) = this.call.as_mut().and_then(|call| call.helper.as_mut()) {
                        helper.send(message);
                    }
                    cx.notify();
                },
            ))
        };
        let echo = clean("clean-echo", t("own_remove_the_echo_of"), self.layout.echo_goes, |layout| {
            layout.echo_goes = !layout.echo_goes
        });
        let noise = clean("clean-noise", t("own_remove_noise"), !self.layout.noise_stays, |layout| {
            layout.noise_stays = !layout.noise_stays
        });
        let note = div()
            .pb(px(10.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(c("windowSubTextFg"))
            .child(t("own_the_microphone_works_for"));
        let list = {
            div()
                .id("devices")
                .mx(px(-24.))
                .px(px(24.))
                .max_h(px(320.))
                .overflow_y_scroll()
                .child(microphones)
                .child(meter)
                .child(
                    div()
                        .pb(px(10.))
                        .child(noise)
                        .child(echo)
                        .child(crate::settings::window::note(t("own_for_calls_with_headphones")).px_0()),
                )
                .child(speakers)
                .child(calls)
                .child(cameras)
                .children(film)
                .child(system)
        };
        div().child(note).child(crate::kit::scroll::scrolled("devices-scroll", list, |bar| bar.solid().edges()))
    }
}

impl Rustgram {
    fn call_client(&self) -> Option<i32> {
        self.td.as_ref().map(|td| td.client)
    }

    pub fn in_call(&self) -> bool {
        let over = |call: &Call| matches!(call.stage, Stage::Ready | Stage::Ended(_));
        self.in_room() || self.call.as_ref().is_some_and(|call| !over(call))
    }

    fn new_call(&mut self, id: i32, user: i64, out: bool, stage: Stage, cx: &mut Context<Self>) {
        self.drop_pictures(cx);
        if stage != Stage::Ready {
            self.pause_for_call(cx);
        }
        self.call_number += 1;
        self.call = Some(Call {
            id,
            user,
            out,
            stage,
            emojis: Vec::new(),
            since: None,
            muted: false,
            small: false,
            helper: None,
            video: false,
            showing: None,
            theirs: false,
            films: Default::default(),
            shown: Default::default(),
            early: Vec::new(),
            tune: None,
            hushed: false,
            awake: None,
            number: self.call_number,
            grows: false,
            spot: Default::default(),
        });
    }

    /// Opens the panel. The call begins with the button there, so that a wrong
    /// click calls nobody.
    pub fn open_call(&mut self, user: i64, cx: &mut Context<Self>) {
        if self.room_to_main(move |main, cx| main.open_call(user, cx), cx) {
            return;
        }
        if self.others_call(cx) {
            self.notify_user(t("own_end_the_call_in").into(), cx);
            return;
        }
        // activateCurrentCall
        if self.in_room() {
            self.call_large(cx);
            return;
        }
        match &mut self.call {
            Some(call) if !matches!(call.stage, Stage::Ready | Stage::Ended(_)) => {
                call.small = false
            }
            _ => self.new_call(0, user, true, Stage::Ready, cx),
        }
        cx.notify();
    }

    pub fn dial(&mut self, video: bool, cx: &mut Context<Self>) {
        if self.call_misses_microphone(cx) {
            return;
        }
        self.pause_for_call(cx);
        let source = video.then(|| self.camera());
        // It opens once the call is connected.
        self.show_in_call(source, cx);
        let Some(call) = &mut self.call else { return };
        call.stage = Stage::Asking;
        call.video = video;
        call.awake = Awake::start();
        let (user, number) = (call.user, call.number);
        cx.notify();
        let Some(client) = self.call_client() else {
            self.pretend(number, cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let asked = functions::create_call(user, protocol(), video, client).await;
            let late = this.update(cx, |this, cx| {
                let same = this.call.as_mut().filter(|call| call.number == number);
                match (asked, same) {
                    (Ok(enums::CallId::CallId(made)), Some(call)) => {
                        if !matches!(call.stage, Stage::Ended(_)) {
                            call.id = made.id;
                            return None;
                        }
                        Some(made.id)
                    }
                    // The user has already closed the panel.
                    (Ok(enums::CallId::CallId(made)), None) => Some(made.id),
                    (Err(error), Some(_)) => {
                        let text = match error.message.as_str() {
                            "USER_PRIVACY_RESTRICTED" => {
                                t("own_this_person_does_not").into()
                            }
                            message => say("own_could_not_call", &[("message", &message)]),
                        };
                        this.end_call(text, cx);
                        None
                    }
                    _ => None,
                }
            });
            if let Ok(Some(id)) = late {
                let _ = functions::discard_call(id, false, String::new(), 0, false, 0, client).await;
            }
        })
        .detach();
    }

    /// Made-up chats answer after a moment.
    fn pretend(&mut self, number: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for (wait, stage) in [
                (700, Stage::Ringing),
                (1500, Stage::Keys),
                (500, Stage::Connecting),
                (600, Stage::Talking),
            ] {
                cx.background_executor().timer(Duration::from_millis(wait)).await;
                let going = this.update(cx, |this, cx| {
                    let call = this.call.as_mut().filter(|call| call.number == number);
                    let Some(call) = call.filter(|c| !matches!(c.stage, Stage::Ended(_))) else {
                        return false;
                    };
                    // One of them talks to somebody else.
                    if call.user == 13 && stage == Stage::Keys {
                        this.end_call(t(BUSY).into(), cx);
                        return false;
                    }
                    call.emojis = ["🐼", "🎈", "🍋", "🚀"].map(String::from).to_vec();
                    if stage == Stage::Talking {
                        (call.theirs, call.hushed, call.grows) = (call.video, true, true);
                        this.pretend_pictures(number, cx);
                    }
                    this.set_stage(stage, cx);
                    true
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn show_demo_call(&mut self, video: bool, cx: &mut Context<Self>) {
        self.new_call(0, 3, false, Stage::Incoming, cx);
        if let Some(call) = &mut self.call {
            call.video = video;
        }
        cx.notify();
    }

    fn set_stage(&mut self, stage: Stage, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        if call.stage == stage {
            return;
        }
        call.tune = match &stage {
            Stage::Ringing => tune!("call_outgoing", Some(0)),
            Stage::Incoming => Tune::ring(),
            Stage::Connecting if call.since.is_none() => tune!("call_connect", None),
            Stage::Ended(text) if text == t(BUSY) => tune!("call_busy", None),
            Stage::Ended(_) if call.stage != Stage::Ready => tune!("call_end", None),
            _ => None,
        };
        if stage == Stage::Talking && call.since.is_none() {
            call.since = Some(Instant::now());
            let number = call.number;
            // The time goes on.
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    let going = this.update(cx, |this, cx| {
                        cx.notify();
                        this.call.as_ref().is_some_and(|call| call.number == number)
                    });
                    if !going.unwrap_or(false) {
                        break;
                    }
                }
            })
            .detach();
        }
        if matches!(stage, Stage::Ended(_)) {
            call.awake = None;
        } else if call.awake.is_none() {
            call.awake = Awake::start();
        }
        call.stage = stage;
        cx.notify();
    }

    /// requestPermissionOrFail: says it if Windows gives no microphone.
    pub fn call_misses_microphone(&mut self, cx: &mut Context<Self>) -> bool {
        let shut = is_microphone_shut();
        if shut {
            let words = t("lng_no_mic_permission").into();
            self.call_sure("", words, t("lng_menu_settings"), "lightButtonFg", |_, cx| {
                // A hidden check opens nothing of Windows.
                if !hidden::on() {
                    cx.open_url("ms-settings:privacy-microphone");
                }
            }, cx);
        }
        shut
    }

    /// Shows the last words for a moment, or until the user calls once more.
    fn end_call(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        if matches!(call.stage, Stage::Ended(_)) {
            return;
        }
        call.helper = None;
        let number = call.number;
        let (talked, stays) = (call.since.is_some(), !call.small && may_redial(&text));
        if self.td.is_none() && talked {
            self.ask_rating(0, false, cx);
        }
        self.drop_pictures(cx);
        self.set_stage(Stage::Ended(text), cx);
        self.resume_after_call(cx);
        if stays {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1800)).await;
            let _ = this.update(cx, |this, cx| {
                if this.call.as_ref().is_some_and(|call| call.number == number) {
                    this.call = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Call::redial
    pub fn redial(&mut self, cx: &mut Context<Self>) {
        let Some((user, video)) = self.call.as_ref().map(|call| (call.user, call.video)) else { return };
        self.open_call(user, cx);
        if self.call.as_ref().is_some_and(|call| call.stage == Stage::Ready) {
            self.dial(video, cx);
        }
    }

    /// pauseOnCall: music and voice messages would mix with the talk, whatever
    /// window plays them.
    pub fn pause_for_call(&mut self, cx: &mut Context<Self>) {
        // The panel of a planned video chat makes room for it.
        self.group.take_if(|group| group.waits);
        self.pause_here(cx);
        self.room_tell_others(Self::pause_here, cx);
    }

    /// A film ends, because it covers what the call is shown on.
    fn pause_here(&mut self, cx: &mut Context<Self>) {
        let going = self.playing.borrow().as_ref().map(|player| {
            let sounds = !player.track.film && !player.state.paused;
            if sounds {
                player.toggle();
            }
            (player.track.film, sounds.then_some((player.track.chat, player.track.message)))
        });
        match going {
            Some((true, _)) => self.stop_playing(cx),
            Some((_, Some(track))) => self.held_by_call = Some(track),
            _ => {}
        }
    }

    /// resumeOnCall: only what the call has stopped, and only if it still waits
    pub fn resume_after_call(&mut self, cx: &mut Context<Self>) {
        self.resume_here(cx);
        self.room_tell_others(Self::resume_here, cx);
    }

    fn resume_here(&mut self, cx: &mut Context<Self>) {
        let Some((chat, message)) = self.held_by_call.take() else { return };
        if let Some(player) = self.playing.borrow().as_ref()
            && player.plays(chat, message)
            && player.state.paused
        {
            player.toggle();
        }
        cx.notify();
    }

    pub fn answer_call(&mut self, video: bool, cx: &mut Context<Self>) {
        if self.call_misses_microphone(cx) {
            return self.hang_up(cx);
        }
        self.pause_for_call(cx);
        let source = video.then(|| self.camera());
        self.show_in_call(source, cx);
        let Some(call) = &self.call else { return };
        let (id, number) = (call.id, call.number);
        self.set_stage(Stage::Keys, cx);
        match self.call_client() {
            Some(client) => self.attempt(t("own_could_not_answer"), cx, async move {
                functions::accept_call(id, protocol(), client).await?;
                Ok(())
            }),
            None => self.pretend(number, cx),
        }
    }

    /// What Telegram is told when the call ends.
    fn discard(&self, lost: bool) -> Option<impl Future<Output = ()> + use<>> {
        self.discard_for(lost, String::new())
    }

    /// With a link the other side comes over into the call of many.
    pub fn discard_for(&self, lost: bool, link: String) -> Option<impl Future<Output = ()> + use<>> {
        let (call, client) = (self.call.as_ref()?, self.call_client()?);
        let id = Some(call.id).filter(|id| *id != 0)?;
        let seconds = call.since.map_or(0, |since| since.elapsed().as_secs() as i32);
        Some(async move {
            let _ = functions::discard_call(id, lost, link, seconds, false, 0, client).await;
        })
    }

    pub fn hang_up(&mut self, cx: &mut Context<Self>) {
        if self.call.as_ref().is_some_and(|call| matches!(call.stage, Stage::Ready | Stage::Ended(_))) {
            self.call = None;
            cx.notify();
            return;
        }
        if let Some(request) = self.discard(false) {
            cx.spawn(async move |_, _| request.await).detach();
        }
        self.end_call(t("lng_call_ended_title").into(), cx);
    }

    /// The other person must not wait for a program that is gone.
    pub fn hang_up_at_exit(&mut self) -> impl Future<Output = ()> + use<> {
        let request = self.discard(false);
        self.call = None;
        async move {
            if let Some(request) = request {
                request.await;
            }
        }
    }

    pub fn toggle_microphone(&mut self, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        call.muted = !call.muted;
        let muted = call.muted;
        if let Some(helper) = &mut call.helper {
            helper.send(json!({ "mute": muted }));
        }
        cx.notify();
    }

    pub fn on_call(&mut self, update: types::Call, cx: &mut Context<Self>) {
        let known = self.call.as_ref().is_some_and(|call| {
            call.id == update.id || call.id == 0 && call.out && call.user == update.user_id
                && update.is_outgoing && call.stage == Stage::Asking
        });
        let over = matches!(update.state, CallState::Discarded(_) | CallState::Error(_));
        if !known {
            let free = self
                .call
                .as_ref()
                .is_none_or(|call| matches!(call.stage, Stage::Ready | Stage::Ended(_)));
            if over || update.is_outgoing {
                return;
            }
            if !free || self.in_room() || self.others_call(cx) {
                // One call at a time; the other one hears that the line is busy.
                if let Some(client) = self.call_client() {
                    let id = update.id;
                    cx.spawn(async move |_, _| {
                        let _ =
                            functions::discard_call(id, false, String::new(), 0, false, 0, client)
                                .await;
                    })
                    .detach();
                }
                return;
            }
            self.new_call(update.id, update.user_id, false, Stage::Asking, cx);
            if let Some(call) = &mut self.call {
                call.video = update.is_video;
            }
        }
        let Some(call) = &mut self.call else { return };
        call.id = update.id;
        if matches!(call.stage, Stage::Ended(_)) {
            return;
        }
        match update.state {
            CallState::Pending(state) if update.is_outgoing => {
                if state.is_received {
                    self.set_stage(Stage::Ringing, cx);
                }
            }
            CallState::Pending(_) => {
                if call.stage == Stage::Asking {
                    self.set_stage(Stage::Incoming, cx);
                    cx.emit(crate::app::accounts::Ask::Call);
                }
            }
            CallState::ExchangingKeys => self.set_stage(Stage::Keys, cx),
            CallState::Ready(ready) => self.connect_call(ready, cx),
            CallState::HangingUp => {}
            CallState::Discarded(types::CallStateDiscarded {
                reason: CallDiscardReason::UpgradeToGroupCall(to), ..
            }) => {
                self.carry_call(Vec::new(), cx);
                let way = types::InputGroupCallLink { link: to.invite_link };
                self.join_link_call(enums::InputGroupCall::Link(way), cx);
            }
            CallState::Discarded(state) => {
                self.end_call(end_text(&state.reason, update.is_outgoing).into(), cx);
                if state.need_rating {
                    self.ask_rating(update.id, update.is_video, cx);
                }
            }
            CallState::Error(state) => {
                self.end_call(format!("{}: {}", t(FAILED), state.error.message), cx)
            }
        }
    }

    /// Brings the window to the front for an incoming call.
    pub fn call_forward(&self, cx: &mut Context<Self>) {
        if hidden::on() {
            return;
        }
        cx.defer(|cx| {
            for window in cx.windows() {
                if window.downcast::<crate::app::accounts::Shell>().is_some() {
                    let _ = window.update(cx, |_, window, cx| crate::app::tray::show(window, cx));
                }
            }
        });
    }

    fn connect_call(&mut self, ready: types::CallStateReady, cx: &mut Context<Self>) {
        let devices = self.call_devices();
        let Some(call) = &mut self.call else { return };
        if call.helper.is_some() {
            return;
        }
        call.emojis = ready.emojis.clone();
        call.grows = ready.is_group_call_supported;
        eprintln!(
            "call: versions {:?}, {} servers, direct {}",
            ready.protocol.library_versions,
            ready.servers.len(),
            ready.allow_p2p
        );
        if version(&ready).is_none() {
            if let Some(request) = self.discard(true) {
                cx.spawn(async move |_, _| request.await).detach();
            }
            self.end_call(t("own_the_app_of_the").into(), cx);
            return;
        }
        let (sender, mut events) = mpsc::unbounded();
        let mut helper = match Helper::start(sender, call.films.clone()) {
            Ok(helper) => helper,
            Err(error) => {
                eprintln!("call: {error:#}");
                self.lose_call(cx);
                return;
            }
        };
        let mut start = start_message(&ready, call.out);
        start["start"]["microphone"] = json!(devices.0);
        start["start"]["speaker"] = json!(devices.1);
        start["start"]["clean"] = self.layout.clean();
        helper.send(start);
        for data in call.early.drain(..) {
            helper.send(json!({ "signal": data }));
        }
        if call.muted {
            helper.send(json!({ "mute": true }));
        }
        if call.showing.is_some() {
            helper.send(crate::calls::call_video::show_message(&call.showing, self.layout.share_sound));
        }
        call.helper = Some(helper);
        let number = call.number;
        self.set_stage(Stage::Connecting, cx);
        cx.spawn(async move |this, cx| {
            // callConnectTimeout
            cx.background_executor().timer(Duration::from_secs(30)).await;
            let _ = this.update(cx, |this, cx| {
                let silent = this.call.as_ref().is_some_and(|call| {
                    call.number == number && call.since.is_none() && call.helper.is_some()
                });
                if silent {
                    this.lose_call(cx);
                }
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                let going = this.update(cx, |this, cx| {
                    let same = this.call.as_ref().is_some_and(|call| call.number == number);
                    if same {
                        this.on_helper(event, cx);
                    }
                    same
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn lose_call(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.discard(true) {
            cx.spawn(async move |_, _| request.await).detach();
        }
        self.end_call(t(LOST).into(), cx);
    }

    fn on_helper(&mut self, event: Value, cx: &mut Context<Self>) {
        if let Some(data) = event["signal"].as_str() {
            let (Some(call), Some(client)) = (&self.call, self.call_client()) else { return };
            let (id, data) = (call.id, data.to_string());
            cx.spawn(async move |_, _| {
                if let Err(error) = functions::send_call_signaling_data(id, data, client).await {
                    eprintln!("call: {}", error.message);
                }
            })
            .detach();
        } else if event.get("seen").is_some() {
            self.take_pictures(cx);
        } else if let Some(hushed) = event["hushed"].as_bool() {
            if let Some(call) = &mut self.call {
                call.hushed = hushed;
            }
            cx.notify();
        } else if let Some(on) = event["theirs"].as_bool() {
            self.set_theirs(on, cx);
        } else if event.get("lost").is_some() {
            self.lose_picture(cx);
        } else if let Some(text) = event["trouble"].as_str().and_then(crate::kit::lang::maybe) {
            self.notify_user(text.into(), cx);
        } else if let Some(muted) = event["muted"].as_bool() {
            if let Some(call) = &mut self.call {
                call.muted = muted;
            }
            cx.notify();
        } else if let Some(state) = event["state"].as_str() {
            eprintln!("call: {state}");
            let over = self.call.as_ref().is_some_and(|c| matches!(c.stage, Stage::Ended(_)));
            match state {
                _ if over => {}
                "connected" => self.set_stage(Stage::Talking, cx),
                "connecting" => self.set_stage(Stage::Connecting, cx),
                _ => self.lose_call(cx),
            }
        }
    }

    pub fn on_call_signal(&mut self, id: i32, data: String) {
        if let Some(call) = self.call.as_mut().filter(|call| call.id == id || call.id == 0) {
            match &mut call.helper {
                Some(helper) => helper.send(json!({ "signal": data })),
                None => call.early.push(data),
            }
        }
    }

    pub fn call_status(&self, call: &Call) -> SharedString {
        match &call.stage {
            Stage::Ready => t("own_choose_a_call_or").into(),
            Stage::Asking => t("own_calling").into(),
            Stage::Ringing => t("own_waiting_for_an_answer").into(),
            Stage::Incoming if call.video => t("own_video_call_2").into(),
            Stage::Incoming => t("own_is_calling_you").into(),
            Stage::Keys => t("own_exchanging_keys").into(),
            Stage::Connecting => t("lng_connecting").into(),
            Stage::Talking => {
                let seconds = call.since.map_or(0, |since| since.elapsed().as_secs());
                model::duration(seconds as i32).into()
            }
            Stage::Ended(text) => text.clone().into(),
        }
    }

    /// The strip over the chats while the panel is put away.
    pub fn call_strip(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        // createCallTopBar: beside the window of the call once somebody talks
        let call = self.call.as_ref().filter(|call| call.small || call.stage == Stage::Talking)?;
        let small = |id, name, cx: &mut Context<Self>, action: fn(&mut Self, &mut Context<Self>)| {
            div()
                .id(id)
                .flex_none()
                .size(px(38.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon(name, c("windowFgActive"), scale))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    action(this, cx)
                }))
        };
        let microphone =
            if call.muted { "calls_call_record_muted" } else { "calls_call_record_active" };
        // The words belong to the button: callBarHangup and callBarRightSkip.
        let hang_up = div()
            .id("strip-end")
            .h_full()
            .pr(px(12.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(div().w(px(41.)).flex().justify_center().child(icon("calls_call_discard", c("windowFgActive"), scale)))
            .child(t("lng_call_bar_hangup"))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.hang_up(cx)
            }));
        Some(
            div()
                .id("call-strip")
                .flex_none()
                .w_full()
                .h(px(38.)) // callBarHeight
                .bg(c(if call.muted { "callBarBgMuted" } else { "callBarBg" }))
                .text_color(c("windowFgActive"))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .flex()
                .items_center()
                .cursor_pointer()
                // updateControlsGeometry: the name is in the middle of the
                // whole bar while both ends leave it the room.
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .child(small("strip-mute", microphone, cx, Self::toggle_microphone))
                        .child(div().pr(px(10.)).child(self.call_status(call))),
                )
                .child(div().min_w_0().truncate().child(emoji::text(&self.chat_name(call.user))))
                .child(div().flex_1().flex().justify_end().child(hang_up))
                .on_click(cx.listener(|this, _, _, cx| this.call_large(cx))),
        )
    }
}

/// Lets two helpers talk to each other, without Telegram and without any sound.
#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, prelude::BASE64_STANDARD as BASE64};

    #[test]
    fn calls_are_named() {
        let call = |discard_reason, duration, is_video, out| {
            let call = types::MessageCall { is_video, discard_reason, duration };
            let CardKind::Call { title, lost, seconds, .. } = note(&call, out) else { panic!() };
            (title, lost, seconds)
        };
        use CallDiscardReason::{Declined, HungUp, Missed};
        assert_eq!(call(HungUp, 3, false, false), ("Входящий звонок".into(), false, 3));
        assert_eq!(call(HungUp, 4, false, true), ("Исходящий звонок".into(), false, 4));
        assert_eq!(call(Missed, 0, false, false), ("Пропущенный звонок".into(), true, 0));
        assert_eq!(call(Missed, 0, false, true).0, "Отменённый звонок");
        assert_eq!(call(Declined, 0, true, false).0, "Отклонённый видеозвонок");
        assert_eq!([length(3), length(60), length(65)], ["3 секунды", "1 минута", "1 мин 5 сек"]);
        assert_eq!(end_text(&Declined, true), "Занято");
    }

    #[test]
    fn the_computer_stays_awake_for_a_call() {
        // Windows keeps this for the thread, and the thread ends with the test.
        stay_awake(true);
        assert!(stay_awake(false).contains(ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED));
        assert!(!stay_awake(false).contains(ES_DISPLAY_REQUIRED));
    }

    #[test]
    fn who_was_not_reached_is_called_again() {
        for (reason, again) in [(CallDiscardReason::Declined, true), (CallDiscardReason::Missed, true)] {
            assert_eq!(may_redial(end_text(&reason, true)), again);
            assert!(!may_redial(end_text(&reason, false)));
        }
        assert!(may_redial(t(LOST)) && may_redial("Звонок не удался: 400"));
        assert!(!may_redial("Звонок завершён") && !may_redial("Программа собеседника не поддерживается"));
    }

    #[test]
    fn the_helper_gets_what_telegram_says() {
        let relay = types::CallServerTypeTelegramReflector { peer_tag: "AQI=".into(), is_tcp: true };
        let ready = types::CallStateReady {
            protocol: protocol(),
            servers: vec![types::CallServer {
                id: 7,
                ip_address: "1.2.3.4".into(),
                ipv6_address: String::new(),
                port: 533,
                r#type: CallServerType::TelegramReflector(relay),
            }],
            config: String::new(),
            encryption_key: BASE64.encode([1; 256]),
            emojis: Vec::new(),
            allow_p2p: true,
            is_group_call_supported: false,
            custom_parameters: String::new(),
        };
        let start = &start_message(&ready, true)["start"];
        assert_eq!(start["servers"][0]["tag"], "AQI=");
        assert!(start["servers"][0]["turn"] == true && start["servers"][0]["tcp"] == true);
        assert_eq!(start["out"], true);
        // Only what the other side takes too
        assert_eq!(start["versions"], json!(["13.0.0"]));
        let mut old = ready.clone();
        old.protocol.library_versions = vec!["8.0.0".into(), "13.0.0".into()];
        assert_eq!(start_message(&old, true)["start"]["versions"], json!(["8.0.0"]));
        old.protocol.library_versions = vec!["11.0.0".into()];
        assert_eq!(version(&old), None);
    }

    /// A file with a pure tone
    fn tone(pitch: u32) -> String {
        let path = std::env::temp_dir().join(format!("rustgram-tone-{pitch}.wav"));
        let turn = pitch as f32 * std::f32::consts::TAU / 48_000.;
        let samples = (0..48_000).flat_map(|i| (((i as f32 * turn).sin() * 9000.) as i16).to_le_bytes());
        std::fs::write(&path, [0; 44].into_iter().chain(samples).collect::<Vec<u8>>()).unwrap();
        path.to_str().unwrap().into()
    }

    /// `RUSTGRAM_HELPER` is a built program. Every version is tried.
    #[test]
    #[ignore = "needs a built program"]
    fn two_helpers_hear_each_other() {
        // Side by side, each pair on its own
        std::thread::scope(|scope| {
            let _ = VERSIONS.map(|version| scope.spawn(move || hear_each_other(version, [440, 1000])));
        });
    }

    /// Whether every corner has its own colour
    fn like_sample(image: &image::RgbaImage) -> bool {
        let (w, h) = image.dimensions();
        let near = |x: u32, y: u32, wanted: [u8; 3]| {
            let [b, g, r, _] = image.get_pixel(w * x / 4, h * y / 4).0;
            [r, g, b].iter().zip(wanted).all(|(got, wanted)| got.abs_diff(wanted) < 40)
        };
        near(1, 1, [200, 30, 30])
            && near(3, 1, [30, 200, 30])
            && near(1, 3, [30, 30, 200])
            && near(3, 3, [220; 3])
    }

    fn hear_each_other(version: &str, pitches: [u32; 2]) {
        let program = std::env::var_os("RUSTGRAM_HELPER").unwrap();
        let (sender, events) = channel::<(usize, Event)>();
        let mut inputs = Vec::new();
        let mut processes = Vec::new();
        for side in 0..2 {
            let mut process = Command::new(&program)
                .arg(FLAG)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .unwrap();
            let mut input = process.stdin.take().unwrap();
            let start = json!({ "start": {
                "out": side == 0,
                "key": BASE64.encode((0..=255).collect::<Vec<u8>>()),
                "servers": [],
                "versions": [version],
                "direct": true,
                "test": tone(pitches[side]),
            }});
            writeln!(input, "{start}").unwrap();
            inputs.push(input);
            let (output, sender) = (process.stdout.take().unwrap(), sender.clone());
            std::thread::spawn(move || {
                let mut output = BufReader::new(output);
                while let Some(event) = read_event(&mut output).unwrap() {
                    let _ = sender.send((side, event));
                }
            });
            processes.push(process);
        }
        let (mut connected, mut heard, mut muted) = ([false; 2], [false; 2], false);
        // Wide, then upright, then nothing any more
        let sizes = ["test:640x360", "test:360x640"];
        let (mut seen, mut own, mut gone_dark) = ([false; 2], [false; 2], false);
        let (mut asked, mut talk_over_film) = (0, false);
        let began = Instant::now();
        let end = began + Duration::from_secs(40);
        let mut computer = false;
        while Instant::now() < end && !(gone_dark && muted && computer) {
            let Ok((side, event)) = events.recv_timeout(Duration::from_secs(1)) else { continue };
            let event = match event {
                Event::Message(event) => event,
                Event::Picture(name, picture) => {
                    let mine = name == crate::calls::call_video::OWN;
                    let image = picture.bgra(false);
                    let upright = image.height() > image.width();
                    let right = like_sample(&image) && upright == ((side == 0) != mine);
                    if mine { own[side] |= right } else { seen[side] |= right }
                    if asked == 1 && seen[1] {
                        writeln!(inputs[1], "{}", json!({ "show": sizes[1] })).unwrap();
                        asked = 2;
                    }
                    continue;
                }
            };
            if event["signal"].is_string() {
                writeln!(inputs[1 - side], "{event}").unwrap();
            }
            connected[side] |= event["state"] == "connected";
            // The voice of the other one, and not only some noise
            let right = event["pitch"]
                .as_u64()
                .is_some_and(|heard| heard.abs_diff(pitches[1 - side] as u64) < 10);
            heard[side] |= right;
            talk_over_film |= right && seen == [true; 2];
            muted |= event["muted"] == true;
            if heard == [true; 2] && asked == 0 {
                writeln!(inputs[0], "{}", json!({ "show": sizes[0] })).unwrap();
                asked = 1;
            }
            if talk_over_film && asked == 2 {
                writeln!(inputs[0], "{}", json!({ "show": null })).unwrap();
                writeln!(inputs[0], "{}", json!({ "mute": true })).unwrap();
                asked = 3;
            }
            gone_dark |= asked == 3 && side == 1 && event["theirs"] == false;
            // The computer is heard though the microphone is off.
            if asked == 3 && gone_dark && muted {
                let sound = json!({ "file": tone(700) });
                writeln!(inputs[0], "{}", json!({ "show": sizes[0], "sound": sound })).unwrap();
                asked = 4;
            }
            computer |= asked == 4
                && side == 1
                && event["pitch"].as_u64().is_some_and(|pitch| pitch.abs_diff(700) < 10);
        }
        println!("{version}: seen {seen:?} own {own:?} over film {talk_over_film} dark {gone_dark} in {:?}", began.elapsed());
        assert_eq!((seen, own, talk_over_film, gone_dark), ([true; 2], [true; 2], true, true), "{version}");
        assert!(computer, "{version}: the computer is not heard");
        // Closing the input is how the program hangs up.
        drop(inputs);
        std::thread::sleep(Duration::from_millis(700));
        let gone = processes.iter_mut().map(|p| p.try_wait().unwrap().is_some()).collect::<Vec<_>>();
        processes.iter_mut().for_each(|process| drop(process.kill()));
        assert_eq!((connected, heard, muted), ([true; 2], [true; 2], true), "{version}");
        assert_eq!(gone, [true; 2]);
    }
}
