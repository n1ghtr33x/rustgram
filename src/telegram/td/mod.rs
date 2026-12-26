//! The bridge to TDLib: starts it, turns its updates into `model` types and
//! sends requests.

use crate::{
    app::login::Login,
    telegram::model::ALL,
    telegram::requests,
    ui::Rustgram,
};
use futures::{StreamExt, channel::mpsc};
use gpui::{Context, prelude::*};
use std::{collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}, rc::Rc, sync::Mutex, thread};
use tdlib_rs::{
    enums::{
        AuthorizationState, Update,
    },
    functions, types,
};

mod content;
mod files;
mod loading;
mod people;
mod sending;
mod signing;
mod updates;

pub use content::*;

pub const HISTORY: usize = 60;
/// TDLib builds the chat ids of supergroups and channels from this number.
pub const CHANNELS: i64 = -1_000_000_000_000;
/// The same for secret chats
pub const SECRETS: i64 = -2_000_000_000_000;

pub struct Td {
    pub client: i32,
    /// Status and membership of groups and channels by chat id
    pub groups: HashMap<i64, requests::Group>,
    /// Custom emoji of reactions that have been asked for
    pub custom_asked: HashSet<i64>,
    config: Config,
    /// Notification settings of the chats, whole, because they are changed as a whole
    pub notify: HashMap<i64, types::ChatNotificationSettings>,
    /// Whether private chats, groups and channels are muted unless set otherwise
    usual: [bool; 3],
    /// Public names of groups and channels by chat id
    pub usernames: HashMap<i64, String>,
    /// Folders whose chats have been asked for
    lists: HashSet<i32>,
    /// Photos shown beside messages
    faces: HashSet<i32>,
    /// Chat photos being downloaded: file id to chat id.
    photos: HashMap<i32, i64>,
    /// Sticker previews that have been asked for.
    pub wanted: HashSet<i32>,
    pub stickers_asked: bool,
    /// Files to play once they are downloaded, with their chats and messages.
    to_play: HashMap<i32, (i64, i64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    api_id: i32,
    api_hash: String,
}

/// The folder with `config.toml` and TDLib's database.
pub fn root() -> PathBuf {
    // Windows starts programs in any folder, so only their own place counts.
    let exe = std::env::current_exe().unwrap_or_default();
    // A checkout without `config.toml` is a root too: a worktree inside the
    // main folder must never find the account that lives above it.
    let here = |dir: &&Path| dir.join("config.toml").exists() || dir.join("Cargo.toml").exists();
    let found = exe.ancestors().skip(1).find(here);
    found.map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from)
}

/// Where TDLib keeps an account.
pub fn folder(account: u32) -> PathBuf {
    root().join(match account {
        1 => "tdlib-data".into(),
        other => format!("tdlib-data-{other}"),
    })
}

/// The updates of one client. TDLib gives the updates of all of them, and the
/// answers to all requests, to a single thread.
pub fn listen(client: i32) -> mpsc::UnboundedReceiver<Update> {
    static CLIENTS: Mutex<Option<HashMap<i32, mpsc::UnboundedSender<Update>>>> = Mutex::new(None);
    let (sender, updates) = mpsc::unbounded();
    let mut clients = CLIENTS.lock().unwrap();
    if clients.is_none() {
        thread::spawn(|| {
            loop {
                let received = tdlib_rs::receive();
                let mut shared = CLIENTS.lock().unwrap();
                let clients = shared.get_or_insert_default();
                if let Some((update, id)) = received {
                    let over = matches!(&update, Update::AuthorizationState(update)
                        if update.authorization_state == AuthorizationState::Closed);
                    let gone = clients.get(&id).is_some_and(|to| to.unbounded_send(update).is_err());
                    if over || gone {
                        clients.remove(&id);
                    }
                }
                // The next client starts another thread.
                if clients.is_empty() {
                    *shared = None;
                    break;
                }
            }
        });
    }
    clients.get_or_insert_default().insert(client, sender);
    updates
}

impl Config {
    /// `Ok(None)` when the file is missing or still has its placeholder values.
    pub fn load() -> Result<Option<Self>, String> {
        match fs::read_to_string(root().join("config.toml")) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Не удалось прочитать config.toml: {e}")),
        }
    }

    fn parse(text: &str) -> Result<Option<Self>, String> {
        let value = |key: &str| {
            text.lines().find_map(|line| {
                let (name, value) = line.split('#').next()?.split_once('=')?;
                (name.trim() == key).then(|| value.trim().trim_matches('"').to_string())
            })
        };
        let id = value("api_id").unwrap_or_default();
        let api_hash = value("api_hash").unwrap_or_default();
        if id.is_empty() || id == "0" || api_hash.is_empty() {
            return Ok(None);
        }
        let api_id = id.parse().map_err(|_| "В config.toml api_id должен быть числом".to_string())?;
        if api_hash.len() != 32 || !api_hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err("В config.toml api_hash должен состоять из 32 символов 0-9 и a-f".into());
        }
        Ok(Some(Self { api_id, api_hash }))
    }
}

impl Rustgram {
    /// Reads the configuration and starts signing in.
    pub fn connect(&mut self, cx: &mut Context<Self>) {
        match Config::load() {
            Ok(Some(config)) => self.start(config, cx),
            Ok(None) => self.login = Some(Login::NeedConfig(None)),
            Err(error) => self.login = Some(Login::NeedConfig(Some(error))),
        }
        cx.notify();
    }

    fn start(&mut self, config: Config, cx: &mut Context<Self>) {
        let client = tdlib_rs::create_client();
        self.td =
            Some(Td {
                client,
                groups: HashMap::new(),
                custom_asked: HashSet::new(),
                config,
                notify: HashMap::new(),
                usual: [false; 3],
                usernames: HashMap::new(),
                lists: HashSet::new(),
                faces: HashSet::new(),
                photos: HashMap::new(),
                wanted: HashSet::new(),
                stickers_asked: false,
                to_play: HashMap::new(),
            });
        self.chats.clear();
        self.folders = vec![all_chats()];
        self.folder = ALL;
        self.people.clear();
        self.profile = None;
        self.call = None;
        self.group = None;
        self.rooms.clear();
        self.drawer = false;
        self.dialog = None;
        self.settings = None;
        self.files = Rc::default();
        self.panel.clear_stickers();
        self.login = Some(Login::Connecting);

        let mut rx = listen(client);
        cx.spawn(async move |this, cx| {
            // TDLib starts sending updates after the first request.
            let _ = functions::set_log_verbosity_level(1, client).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Some(update) = rx.next().await {
                // Take everything that is already waiting to draw once.
                let mut batch = vec![update];
                while let Ok(update) = rx.try_recv() {
                    batch.push(update);
                }
                let result = this.update(cx, |this, cx| {
                    let mut changed = false;
                    for update in batch {
                        changed |= this.on_update(update, cx);
                    }
                    if changed {
                        this.refresh();
                    }
                    cx.notify();
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Runs a request whose only interesting outcome is an error.
    pub fn request<F>(&self, cx: &mut Context<Self>, request: F)
    where
        F: Future<Output = Result<(), types::Error>> + 'static,
    {
        cx.spawn(async move |this, cx| {
            if let Err(error) = request.await {
                let _ = this.update(cx, |this, cx| this.on_error(error, cx));
            }
        })
        .detach();
    }

    fn on_error(&mut self, error: types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        match &mut self.login {
            Some(Login::Password { error: shown, .. }) => {
                *shown = Some(if error.message == "PASSWORD_HASH_INVALID" {
                    "Неверный пароль".into()
                } else {
                    error.message
                });
            }
            Some(Login::Entry(entry)) => {
                entry.busy = false;
                entry.error = Some(crate::settings::account::explain(&error.message));
            }
            Some(login) => *login = Login::Failed(error.message),
            None => {}
        }
        cx.notify();
    }

    /// Like `request`, but tells the user when it fails.
    pub fn attempt<F>(&self, failure: &'static str, cx: &mut Context<Self>, request: F)
    where
        F: Future<Output = Result<(), types::Error>> + 'static,
    {
        cx.spawn(async move |this, cx| {
            if let Err(error) = request.await {
                eprintln!("TDLib: {} {}", error.code, error.message);
                let text = format!("{failure}: {}", error.message);
                let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chats_follow_the_usual_setting() {
        let mut settings = types::ChatNotificationSettings {
            use_default_mute_for: true,
            ..Default::default()
        };
        assert!(is_muted(&settings, true) && !is_muted(&settings, false));
        settings.use_default_mute_for = false;
        assert!(!is_muted(&settings, true));
        settings.mute_for = 60;
        assert!(is_muted(&settings, false));
    }

    #[test]
    fn config_is_validated() {
        assert_eq!(Config::parse("api_id = 0\napi_hash = \"\""), Ok(None));
        assert_eq!(Config::parse(""), Ok(None));
        let hash = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            Config::parse(&format!("# note\napi_id = 12 # id\napi_hash = \"{hash}\"")),
            Ok(Some(Config { api_id: 12, api_hash: hash.into() }))
        );
        assert!(Config::parse("api_id = 12\napi_hash = \"short\"").is_err());
        assert!(Config::parse(&format!("api_id = x\napi_hash = \"{hash}\"")).is_err());
    }

    /// Offline: checks that the DLL loads and that its JSON reaches our types.
    #[test]
    fn tdlib_starts_and_asks_for_parameters() {
        let client = tdlib_rs::create_client();
        // Only one thread of the program may receive, in tests too.
        let mut updates = listen(client);
        futures::executor::block_on(async {
            assert!(functions::set_log_verbosity_level(0, client).await.is_ok());
            loop {
                let update = updates.next().await.expect("an update");
                if let Update::AuthorizationState(update) = update {
                    assert_eq!(update.authorization_state, AuthorizationState::WaitTdlibParameters);
                    break;
                }
            }
        });
    }

    #[test]
    fn birthdays() {
        let date = |year| types::Birthdate { day: 5, month: 3, year };
        assert_eq!(birthday(&date(0)), "5 марта");
        assert_eq!(birthday(&date(1990)), "5 марта 1990");
    }

    #[test]
    fn russian_plurals() {
        let word = |n| members(n, false);
        assert_eq!(word(1), "1 участник");
        assert_eq!(word(3), "3 участника");
        assert_eq!(word(12), "12 участников");
        assert_eq!(word(21), "21 участник");
        assert_eq!(word(0), "группа");
    }
}
