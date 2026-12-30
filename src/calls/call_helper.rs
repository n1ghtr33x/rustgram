//! The sound of a call, of two people or of a group. It runs in a process of its own, started by the program
//! with `--call-helper`, because the library for it is large and foreign: a
//! crash there must not take the chats along, and it never sees the account.
//!
//! Both sides write a line of JSON for each message.

use crate::{
    calls::call_sound::{PIECE, Queue, Running, Voice, listen, pitch, play, read},
    calls::call_video::{OWN, Outlet, Picture, THEIRS, show},
    calls::computer_sound::{self, Whose},
    media::record::{CHOSEN, RATE},
};
use anyhow::{Context as _, Result};
use base64::{Engine as _, prelude::BASE64_STANDARD as BASE64};
use ntgcalls::{
    AudioDescription, Codec, ConnectionKind, ConnectionMode, ConnectionState, DeviceInfo, Format,
    FrameData, MediaDescription, MediaSegmentPartStatus, MediaSegmentQuality, MediaSource, NTgCalls, RTCServer, SsrcGroup, SsrcMapping, StreamDevice, StreamMode, StreamStatus, VideoDescription, VideoRotation,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead as _, Write as _},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{Receiver, UnboundedSender, channel, unbounded_channel};

pub const FLAG: &str = "--call-helper";
/// What the library speaks, the best first like Telegram Desktop: both sides
/// take the first one of the list they agree on.
pub const VERSIONS: [&str; 4] = ["13.0.0", "12.0.0", "9.0.0", "8.0.0"];
pub const LAYERS: (i32, i32) = (92, 92);
/// The library wants a number for the call; there is only one here.
const CALL: i64 = 1;

pub fn say(message: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

/// The sound comes from and goes to `call_sound`. Without a named format the
/// library takes it for finished Opus packets, and only noise comes out. It is
/// the same with pictures, which are stretched to the size that is named.
fn outside(camera: Option<(i16, i16)>, screen: Option<(i16, i16)>) -> MediaDescription {
    let sound = AudioDescription {
        media_source: MediaSource::External,
        sample_rate: RATE,
        channel_count: 1,
        input: String::new(),
        keep_open: false,
        bitrate: None,
        format: Some(Format::Pcm),
        max_delay_ms: None,
    };
    let pictures = |(width, height)| VideoDescription {
        media_source: MediaSource::External,
        width,
        height,
        fps: 30,
        input: String::new(),
        keep_open: false,
        format: Some(Format::I420),
        decoder: None,
        encoder: None,
        hdr: None,
        adaptive_fps: None,
    };
    MediaDescription {
        microphone: Some(sound),
        speaker: None,
        camera: camera.map(pictures),
        screen: screen.map(pictures),
    }
}

/// The next picture of the camera (0) or of the screen in a group (1)
async fn next(seen: &mut [Receiver<Picture>; 2]) -> Option<(usize, Picture)> {
    let [camera, screen] = seen;
    tokio::select! {
        Some(picture) = camera.recv() => Some((0, picture)),
        Some(picture) = screen.recv() => Some((1, picture)),
        else => None,
    }
}

/// Everything that is shown at the moment. In a group the sound of the computer
/// goes along with the screen, beside the voice.
fn shown_media(named: &[Option<((u32, u32), Instant)>; 2], sound: bool) -> MediaDescription {
    let [camera, screen] = named.map(|named| named.map(|((w, h), _)| (w as i16, h as i16)));
    let media = outside(camera, screen);
    let speaker = media.microphone.clone().filter(|_| sound && screen.is_some());
    MediaDescription { speaker, ..media }
}

fn sound_data(piece: &[i16]) -> Vec<u8> {
    piece.iter().flat_map(|sample| sample.to_le_bytes()).collect()
}

fn server(value: &Value) -> Option<RTCServer> {
    let text = |name: &str| value[name].as_str().map(String::from);
    let flag = |name: &str| value[name].as_bool().unwrap_or(false);
    Some(RTCServer {
        id: value["id"].as_i64()? as u64,
        ipv4: text("ipv4")?,
        ipv6: text("ipv6")?,
        port: value["port"].as_u64()?.try_into().ok()?,
        username: text("username"),
        password: text("password"),
        turn: flag("turn"),
        stun: flag("stun"),
        tcp: flag("tcp"),
        peer_tag: value["tag"].as_str().and_then(|tag| BASE64.decode(tag).ok()),
    })
}

/// How Windows calls a device, whatever its place in the list
fn device_id(device: &DeviceInfo) -> String {
    let data: Value = serde_json::from_str(&device.metadata).unwrap_or_default();
    data["uid"].as_str().unwrap_or_default().into()
}

/// The library puts these two before the devices themselves.
const DEFAULT: &str = "Default - ";
const TALKING: &str = "Communication - ";

/// All devices as pairs of an id and a name; the one of Windows has no id.
fn device_list() -> Result<Value> {
    let devices = NTgCalls::get_media_devices()?;
    let list = |list: &[DeviceInfo]| {
        list.iter()
            .filter(|device| !device.name.starts_with(TALKING))
            .map(|device| match device.name.strip_prefix(DEFAULT) {
                Some(name) => json!(["", name]),
                None => json!([device_id(device), device.name]),
            })
            .collect::<Vec<_>>()
    };
    Ok(json!({ "microphones": list(&devices.microphone), "speakers": list(&devices.speaker) }))
}

/// The devices in use
struct Sound {
    voice: Arc<Voice>,
    pieces: UnboundedSender<Vec<i16>>,
    /// Checks speak from a file and hear nothing aloud.
    test: Option<String>,
    microphone: Option<Running>,
    speaker: Option<Running>,
}

impl Sound {
    /// Opens the devices that are named; the others go on.
    fn open(&mut self, named: &Value) {
        let id = |value: &Value| value.as_str().map(String::from);
        if let Some(path) = &self.test {
            self.microphone.get_or_insert_with(|| read(self.pieces.clone(), path.clone()));
            return;
        }
        if let Some(chosen) = named.get("microphone") {
            // The old one goes first.
            self.microphone = None;
            *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner) = id(chosen);
            self.microphone = Some(listen(self.pieces.clone(), || {
                say(json!({ "trouble": "own_the_microphone_did_not" }))
            }));
        }
        if let Some(chosen) = named.get("speaker") {
            self.speaker = None;
            self.speaker = Some(play(&self.voice, id(chosen), || {
                say(json!({ "trouble": "own_could_not_turn_the" }))
            }));
        }
    }
}

async fn connect(calls: &NTgCalls, start: &Value) -> Result<()> {
    let key = BASE64.decode(start["key"].as_str().context("no key")?)?;
    let servers: Vec<_> =
        start["servers"].as_array().context("no servers")?.iter().filter_map(server).collect();
    let versions: Vec<String> = start["versions"]
        .as_array()
        .context("no versions")?
        .iter()
        .filter_map(|version| version.as_str().map(String::from))
        .collect();
    let direct = start["direct"].as_bool().unwrap_or(false);
    let extra = start["extra"].as_str().filter(|extra| !extra.is_empty());
    calls.create_p2p_call(CALL).await?;
    // Without a size theirs come in their own.
    let back = (0, 0);
    // The voice of the other person counts as their microphone.
    calls.set_stream_sources(CALL, StreamMode::Playback, &outside(Some(back), Some(back))).await?;
    calls.set_stream_sources(CALL, StreamMode::Capture, &outside(None, None)).await?;
    calls.skip_exchange(CALL, &key, start["out"].as_bool().unwrap_or(false)).await?;
    calls.connect_p2p(CALL, &servers, &versions, direct, extra).await?;
    Ok(())
}

/// Prepares the call of a group. Telegram gets the returned text and answers it.
/// A call by link is sealed; it needs to know the user.
async fn enter(calls: &NTgCalls, sealed: Option<i64>) -> Result<String> {
    let join = match sealed {
        Some(me) => {
            crate::calls::call_seal::take_over()?;
            // The library only makes such a call out of one of two people. TDLib
            // has the keys, those of the library are of no use.
            calls.create_p2p_call(CALL).await?;
            calls.init_conference(CALL, me, None).await?.payload
        }
        None => calls.create_call(CALL).await?,
    };
    let back = (0, 0);
    calls.set_stream_sources(CALL, StreamMode::Playback, &outside(Some(back), Some(back))).await?;
    calls.set_stream_sources(CALL, StreamMode::Capture, &outside(None, None)).await?;
    Ok(join)
}

/// Who is speaking and how loud, by the number of their sound; the user is number zero.
#[derive(Default)]
struct Speakers {
    /// When they were heard last
    last: HashMap<i32, Instant>,
    /// Their loudest sample since that was told, and whether it was more than nothing then
    loud: HashMap<i32, (u16, bool)>,
}

/// Somebody who is quiet for so long has stopped speaking.
const PAUSE: Duration = Duration::from_millis(600);

impl Speakers {
    /// Returns whether somebody has just begun to speak.
    fn hear(&mut self, source: i32, samples: &[i16]) -> bool {
        let peak = samples.iter().map(|sample| sample.unsigned_abs()).max().unwrap_or(0);
        let loudest = &mut self.loud.entry(source).or_default().0;
        *loudest = peak.max(*loudest);
        let sum: f64 = samples.iter().map(|s| *s as f64 * *s as f64).sum();
        let loud = (sum / samples.len().max(1) as f64).sqrt() > 350.;
        loud && self.last.insert(source, Instant::now()).is_none()
    }

    /// The loudness of those who are heard, and zero once for who is not any more.
    /// A sample of 4000 is as loud as it gets, as in tgcalls.
    fn levels(&mut self) -> Option<Value> {
        let mut levels = serde_json::Map::new();
        self.loud.retain(|source, (loudest, told)| {
            let level = (std::mem::take(loudest) as f64 / 40.).min(100.).round() / 100.;
            // The noise of a quiet room is nothing.
            let level = if level < 0.05 { 0. } else { level };
            if level > 0. || *told {
                levels.insert(source.to_string(), json!(level));
            }
            *told = level > 0.;
            *told
        });
        (!levels.is_empty()).then(|| levels.into())
    }

    /// Those who have stopped
    fn quiet(&mut self) -> Vec<i32> {
        let over: Vec<i32> =
            self.last.iter().filter(|(_, last)| last.elapsed() > PAUSE).map(|(id, _)| *id).collect();
        self.last.retain(|id, _| !over.contains(id));
        over
    }
}

/// The groups of numbers that belong to a film
fn film_sources(value: &Value) -> Vec<SsrcGroup> {
    let group = |value: &Value| {
        let sources = value["sources"].as_array()?;
        Some(SsrcGroup {
            semantics: value["semantics"].as_str()?.into(),
            ssrcs: sources.iter().filter_map(|id| Some(id.as_i64()? as u32)).collect(),
        })
    };
    value.as_array().into_iter().flatten().filter_map(group).collect()
}

async fn talk() -> Result<()> {
    let mut calls = NTgCalls::new();
    calls.on_signaling_data(|_, data| say(json!({ "signal": BASE64.encode(data) })));
    calls.on_connection_change(|_, info| {
        // The screen of the user in a group has a connection of its own.
        if info.kind == ConnectionKind::Presentation {
            if matches!(info.state, ConnectionState::Failed | ConnectionState::Timeout) {
                say(json!({ "lost": true, "screen": true }));
            }
            return;
        }
        let state = match info.state {
            ConnectionState::Connecting => "connecting",
            ConnectionState::Connected => "connected",
            ConnectionState::Failed | ConnectionState::Timeout | ConnectionState::Closed => "failed",
        };
        say(json!({ "state": state }));
    });
    let outlet = Outlet::start();
    let shown = outlet.clone();
    // The names of the films that are watched, by the numbers of their pictures.
    // One that is watched no longer has no name: its last pictures still come.
    let films = Arc::new(Mutex::new(HashMap::<u32, String>::new()));
    let numbered = films.clone();
    // Whether the other side shows its camera and its screen
    let theirs = Mutex::new([false; 2]);
    calls.on_remote_source_change(move |_, source| {
        let place = match source.device {
            StreamDevice::Camera => 0,
            StreamDevice::Screen => 1,
            // Without its sound such a microphone is not active: MediaStateMessage
            StreamDevice::Microphone => return say(json!({ "hushed": source.state != StreamStatus::Active })),
            _ => return,
        };
        let mut theirs = theirs.lock().unwrap_or_else(PoisonError::into_inner);
        theirs[place] = source.state == StreamStatus::Active;
        say(json!({ "theirs": theirs.contains(&true) }));
    });
    // Very large groups are listened to in pieces, which only TDLib can get.
    calls.on_request_broadcast_timestamp(|_| say(json!({ "clock": true })));
    calls.on_request_broadcast_part(|_, part| {
        let quality = match part.quality {
            MediaSegmentQuality::None => None,
            MediaSegmentQuality::Thumbnail => Some("low"),
            MediaSegmentQuality::Medium => Some("medium"),
            MediaSegmentQuality::Full => Some("full"),
        };
        say(json!({ "part": {
            "segment": part.segment_id,
            "part": part.part_id,
            "time": part.timestamp,
            "update": part.quality_update,
            "channel": part.channel_id,
            "quality": quality,
        }}));
    });
    let voice = Arc::new(Voice::default());
    let speakers = Arc::new(Mutex::new(Speakers::default()));
    let grouped = Arc::new(AtomicBool::new(false));
    let (listening, in_group) = (speakers.clone(), grouped.clone());
    let (first, heard) = (AtomicBool::new(true), voice.clone());
    // Only checks want to know the pitch.
    let testing = Arc::new(AtomicBool::new(false));
    let (tested, second) = (testing.clone(), Mutex::new(HashMap::<i32, Vec<i16>>::new()));
    calls.on_frames(move |_, mode, device, frames| {
        if mode != StreamMode::Playback {
            return;
        }
        if matches!(device, StreamDevice::Camera | StreamDevice::Screen) {
            let films = numbered.lock().unwrap_or_else(PoisonError::into_inner);
            let mut watched = films.values().filter(|name| !name.is_empty());
            let first = watched.next();
            let count = first.iter().count() + watched.count();
            for frame in frames.iter() {
                // A single film needs no number to be known.
                let name = films.get(&(frame.ssrc as u32)).or(first.filter(|_| count < 2));
                if name.is_none_or(|name| !name.is_empty()) {
                    shown.put_frame(name.map_or(THEIRS, String::as_str), frame, count);
                }
            }
            return;
        }
        for (source, samples) in heard.hear(&frames) {
            let loud = samples.iter().any(|sample| sample.unsigned_abs() > 2000);
            if loud && first.swap(false, Relaxed) {
                say(json!({ "heard": true }));
            }
            if in_group.load(Relaxed)
                && listening.lock().unwrap_or_else(PoisonError::into_inner).hear(source, &samples)
            {
                say(json!({ "speaks": source, "on": true }));
            }
            if tested.load(Relaxed) && !first.load(Relaxed) {
                let mut second = second.lock().unwrap_or_else(PoisonError::into_inner);
                let second = second.entry(source).or_default();
                second.extend(samples);
                if second.len() >= RATE as usize {
                    say(json!({ "pitch": pitch(second), "of": source }));
                    second.clear();
                }
            }
        }
    });
    let (pieces, mut spoken) = unbounded_channel::<Vec<i16>>();
    let mut sound = Sound { voice, pieces, test: None, microphone: None, speaker: None };
    // Two pictures at most wait to be sent.
    let ((camera, cameras), (screen, screens)) = (channel::<Picture>(2), channel(2));
    let (pictures, mut seen) = ([camera, screen], [cameras, screens]);
    // In a group the screen is shown beside the camera. In a call of two there
    // is only the first place, for either of them.
    let mut showing: [Option<Running>; 2] = [None, None];
    // The sizes that the library knows, and since when
    let mut named: [Option<((u32, u32), Instant)>; 2] = [None; 2];
    let mut silent = false;
    // What the computer plays while something is shown
    let mut computer: Option<Running> = None;
    let (played, mut plays) = unbounded_channel::<Vec<i16>>();
    let mut beside = Queue::default();
    // Only the level of the microphone is wanted, and nobody hears it.
    let mut trying = false;
    // Where the films that are watched come from, by their names
    let mut groups: HashMap<String, Value> = HashMap::new();
    // kBlobUpdateInterval
    let mut check = tokio::time::interval(Duration::from_millis(100));
    let began = Instant::now();
    let (sender, mut lines) = unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(message) = serde_json::from_str::<Value>(&line) {
                // The threads that wait for these must not wait for anything else.
                if !crate::calls::call_seal::answer(&message) {
                    let _ = sender.send(message);
                }
            }
        }
        // The program has gone or hung up.
        std::process::exit(0);
    });
    loop {
        let message = tokio::select! {
            message = lines.recv() => message,
            _ = check.tick() => {
                // The thread of the sound needs them too and may not wait for a pipe.
                let (quiet, levels) = {
                    let mut speakers = speakers.lock().unwrap_or_else(PoisonError::into_inner);
                    (speakers.quiet(), speakers.levels())
                };
                for source in quiet {
                    say(json!({ "speaks": source, "on": false }));
                }
                if let Some(levels) = levels {
                    say(json!({ "levels": levels }));
                }
                continue;
            }
            Some(mut piece) = spoken.recv() => {
                sound.voice.cleaner.clean(&mut piece);
                if (grouped.load(Relaxed) || trying)
                    && !silent
                    && speakers.lock().unwrap_or_else(PoisonError::into_inner).hear(0, &piece)
                {
                    say(json!({ "speaks": 0, "on": true }));
                }
                if silent {
                    piece.fill(0);
                }
                // Two people have a single sound for everything.
                if computer.is_some() && !grouped.load(Relaxed) {
                    let mut more = [0; PIECE];
                    beside.take(&mut more);
                    for (sample, more) in piece.iter_mut().zip(more) {
                        *sample = sample.saturating_add(more);
                    }
                }
                let data = sound_data(&piece);
                let about = FrameData {
                    absolute_capture_timestamp_ms: began.elapsed().as_millis() as i64,
                    rotation: VideoRotation::VideoRotation0,
                    width: 0,
                    height: 0,
                    codec: Codec::Pcm,
                    keyframe: false,
                };
                // Nobody takes it before the call is connected.
                let _ = calls
                    .send_external_frame(CALL, StreamDevice::Microphone, &data, &about)
                    .await;
                continue;
            }
            Some(piece) = plays.recv() => {
                if computer.is_none() {
                    continue;
                }
                if !grouped.load(Relaxed) {
                    beside.put(&piece);
                    continue;
                }
                let about = FrameData {
                    absolute_capture_timestamp_ms: began.elapsed().as_millis() as i64,
                    rotation: VideoRotation::VideoRotation0,
                    width: 0,
                    height: 0,
                    codec: Codec::Pcm,
                    keyframe: false,
                };
                let _ = calls
                    .send_external_frame(CALL, StreamDevice::Speaker, &sound_data(&piece), &about)
                    .await;
                continue;
            }
            Some((place, picture)) = next(&mut seen) => {
                if showing[place].is_none() {
                    continue;
                }
                let size = (picture.width, picture.height);
                if named[place].is_none_or(|(known, _)| known != size) {
                    // A window that is being pulled larger changes all the time.
                    if named[place].is_some_and(|(_, since)| since.elapsed() < Duration::from_millis(400)) {
                        continue;
                    }
                    let old = named[place].replace((size, Instant::now()));
                    let media = shown_media(&named, grouped.load(Relaxed) && computer.is_some());
                    if let Err(error) =
                        calls.set_stream_sources(CALL, StreamMode::Capture, &media).await
                    {
                        eprintln!("call: show: {error:?}");
                        named[place] = old;
                        showing[place] = None;
                        say(json!({ "lost": true, "screen": place == 1 }));
                        continue;
                    }
                }
                let about = FrameData {
                    absolute_capture_timestamp_ms: began.elapsed().as_millis() as i64,
                    rotation: VideoRotation::VideoRotation0,
                    width: picture.width as u16,
                    height: picture.height as u16,
                    codec: Codec::I420,
                    keyframe: false,
                };
                let device = [StreamDevice::Camera, StreamDevice::Screen][place];
                let _ = calls.send_external_frame(CALL, device, &picture.data, &about).await;
                // The user knows their screen; the camera is worth more to see.
                if place == 0 || showing[0].is_none() {
                    outlet.put(OWN, picture);
                }
                continue;
            }
        };
        let Some(message) = message else { break };
        if message.get("start").is_some() {
            let start = &message["start"];
            if start["group"] == true {
                grouped.store(true, Relaxed);
                say(json!({ "join": enter(&calls, start["sealed"].as_i64()).await? }));
            } else {
                connect(&calls, start).await?;
            }
            sound.voice.cleaner.choose(&start["clean"]);
            sound.test = start["test"].as_str().map(String::from);
            testing.store(sound.test.is_some(), Relaxed);
            sound.open(start);
        } else if let Some(answer) = message["connect"].as_str() {
            let screen = message["screen"] == true;
            match calls.connect(CALL, answer, screen).await {
                Ok(()) if !screen => {
                    let mode = calls.get_connection_mode(CALL).await?;
                    let pieces = matches!(mode, ConnectionMode::Stream | ConnectionMode::Rtmp);
                    say(json!({ "pieces": pieces }));
                }
                Ok(()) => {}
                Err(error) if screen => {
                    eprintln!("call: screen: {error:?}");
                    say(json!({ "lost": true, "screen": true }));
                }
                Err(error) => return Err(error.into()),
            }
        } else if let Some(volumes) = message["volumes"].as_object() {
            let read = |(id, volume): (&String, &Value)| {
                Some((id.parse().ok()?, volume.as_f64()? as f32))
            };
            sound.voice.set_volumes(volumes.iter().filter_map(read).collect());
        } else if let Some(voices) = message["voices"].as_array() {
            // Whose sound it is decides which key opens it.
            let read = |pair: &Value| {
                Some(SsrcMapping { user_id: pair[0].as_i64()?, ssrc: pair[1].as_i64()? as i32 })
            };
            let voices: Vec<_> = voices.iter().filter_map(read).collect();
            if let Err(error) = calls.update_audio_ssrc_mappings(CALL, &voices).await {
                eprintln!("call: voices: {error:?}");
            }
        } else if let Some(wanted) = message["watch"].as_array() {
            // Those that are watched already go on, unless they come from elsewhere now.
            let (known, gone): (Vec<_>, Vec<_>) = {
                let films = films.lock().unwrap_or_else(PoisonError::into_inner);
                let watched = films.iter().filter(|(_, name)| !name.is_empty());
                watched.map(|(number, name)| (*number, name.clone())).partition(|(_, name)| {
                    wanted.iter().any(|film| film["endpoint"] == **name && groups.get(name) == Some(&film["groups"]))
                })
            };
            for (number, old) in &gone {
                films.lock().unwrap_or_else(PoisonError::into_inner).insert(*number, String::new());
                let _ = calls.remove_incoming_video(CALL, old).await;
            }
            for film in wanted {
                let Some(name) = film["endpoint"].as_str() else { continue };
                if known.iter().any(|(_, old)| old == name) {
                    continue;
                }
                let sources = film_sources(&film["groups"]);
                match calls.add_incoming_video(CALL, film["user"].as_i64().unwrap_or(0), name, &sources).await {
                    Ok(number) => {
                        films.lock().unwrap_or_else(PoisonError::into_inner).insert(number, name.into());
                        groups.insert(name.to_string(), film["groups"].clone());
                    }
                    Err(error) => eprintln!("call: watch: {error:?}"),
                }
            }
        } else if let Some(named) = message.get("listen") {
            trying = true;
            sound.open(named);
        } else if let Some(time) = message["clock"].as_i64() {
            let _ = calls.send_broadcast_timestamp(CALL, time).await;
        } else if let Some(part) = message.get("part") {
            let data = part["data"].as_str().and_then(|data| BASE64.decode(data).ok());
            let status = match (&data, part["again"] == true) {
                (Some(_), _) => MediaSegmentPartStatus::Success,
                (None, true) => MediaSegmentPartStatus::ResyncNeeded,
                (None, false) => MediaSegmentPartStatus::NotReady,
            };
            let segment = part["segment"].as_i64().unwrap_or(0);
            let number = part["part"].as_i64().unwrap_or(0) as i32;
            let update = part["update"] == true;
            let _ = calls
                .send_broadcast_part(CALL, segment, number, status, update, data.as_deref())
                .await;
        } else if message.get("list").is_some() {
            say(json!({ "devices": device_list()? }));
        } else if let Some(clean) = message.get("clean") {
            sound.voice.cleaner.choose(clean);
        } else if message.get("devices").is_some() {
            sound.open(&message["devices"]);
        } else if let Some(data) = message["signal"].as_str() {
            if let Ok(data) = BASE64.decode(data)
                && let Err(error) = calls.send_signaling_data(CALL, &data).await
            {
                eprintln!("call: signal: {error:?}");
            }
        } else if let Some(source) = message.get("show") {
            let group = grouped.load(Relaxed);
            let place = (group && message["screen"] == true) as usize;
            // The old one goes first, and nothing of it is sent any more.
            let before = showing[place].take().is_some();
            while seen[place].try_recv().is_ok() {}
            named[place] = None;
            // The sound of the computer belongs to the screen.
            let whole = !group || place == 1;
            let sounded = whole && computer.take().is_some();
            if whole {
                while plays.try_recv().is_ok() {}
                beside = Queue::default();
            }
            let source = source.as_str();
            // In a group the screen has a connection of its own. In a call of
            // two it goes the way of the camera: Telegram's own programs only
            // look for one picture there.
            if place == 1 {
                if before {
                    let _ = calls.stop_presentation(CALL).await;
                }
                if source.is_some() {
                    match calls.init_presentation(CALL).await {
                        Ok(join) => say(json!({ "present": join })),
                        Err(error) => {
                            eprintln!("call: screen: {error:?}");
                            say(json!({ "lost": true, "screen": true }));
                            continue;
                        }
                    }
                }
            }
            if let Some(source) = source {
                let sound = &message["sound"];
                if let Some(whose) = Whose::read(sound) {
                    let played = played.clone();
                    let heard = move |piece: &[i16]| drop(played.send(piece.to_vec()));
                    computer = Some(computer_sound::listen(whose, heard, || {
                        say(json!({ "trouble": "own_the_sound_of_the" }))
                    }));
                } else if let Some(path) = sound["file"].as_str() {
                    // For checks
                    computer = Some(read(played.clone(), path.into()));
                }
                let trouble = move || say(json!({ "lost": true, "screen": place == 1 }));
                showing[place] = Some(show(source, pictures[place].clone(), trouble));
            } else {
                let media = shown_media(&named, group && computer.is_some());
                if let Err(error) = calls.set_stream_sources(CALL, StreamMode::Capture, &media).await {
                    eprintln!("call: show: {error:?}");
                }
            }
            // The library mutes everything at once, the computer too. So while that
            // is heard, silence is sent in place of the voice.
            if silent && computer.is_some() {
                let _ = calls.unmute(CALL).await;
            } else if silent && sounded {
                let _ = calls.mute(CALL).await;
            }
            say(json!({ "showing": source, "screen": place == 1 }));
        } else if let Some(muted) = message["mute"].as_bool() {
            silent = muted;
            let done = if muted && computer.is_none() {
                calls.mute(CALL).await
            } else {
                calls.unmute(CALL).await
            };
            // What is shown is always what is sent.
            silent |= done.is_err();
            say(json!({ "muted": silent }));
        }
    }
    Ok(())
}

/// The whole life of the helper.
pub fn run() {
    // Sizes of windows in real pixels
    // SAFETY: a plain call, before anything else.
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build();
    let done = runtime.context("no threads").and_then(|runtime| runtime.block_on(talk()));
    if let Err(error) = done {
        eprintln!("call: {error:#}");
        say(json!({ "state": "failed" }));
    }
    // The library may hang while it cleans up.
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_speaks_what_we_offer() {
        let known = NTgCalls::get_protocol().unwrap();
        let mut ours = VERSIONS;
        ours.reverse();
        assert_eq!(known.library_versions, ours);
        assert_eq!((known.min_layer, known.max_layer), LAYERS);
        assert!(known.udp_p2p && known.udp_reflector);
    }

    #[test]
    fn loudness_is_told_until_it_is_quiet() {
        let mut speakers = Speakers::default();
        speakers.hear(7, &[0, -2000, 100]);
        speakers.hear(7, &[1000]);
        speakers.hear(0, &[i16::MIN]);
        speakers.hear(5, &[100]);
        assert_eq!(speakers.levels(), Some(json!({ "7": 0.5, "0": 1.0 })));
        speakers.hear(7, &[50]);
        assert_eq!(speakers.levels(), Some(json!({ "7": 0.0, "0": 0.0 })));
        // Nothing is said about silence.
        speakers.hear(7, &[50]);
        assert_eq!(speakers.levels(), None);
    }

    #[test]
    fn servers_are_understood() {
        let relay = json!({ "id": -5, "ipv4": "1.2.3.4", "ipv6": "", "port": 533, "turn": true, "tag": "AQI=" });
        let relay = server(&relay).unwrap();
        assert_eq!((relay.port, relay.peer_tag), (533, Some(vec![1, 2])));
        assert!(relay.turn && !relay.stun && relay.username.is_none());
        assert!(server(&json!({ "id": 1, "ipv4": "1.2.3.4", "ipv6": "", "port": 99999 })).is_none());
    }
}
