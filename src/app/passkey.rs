//! Passkeys: what Telegram asks for, the windows of Windows that answer, and
//! the page with the keys of the account. webauthn_win.cpp,
//! data_passkey_deserialize.cpp, settings_passkeys.cpp

use crate::{
    app::{hidden, safety::What},
    kit::{
        icons::icon,
        lang::{t, tf},
        theme::c,
    },
    media::viewer::full_date,
    settings::window::{gap, note, note_link, plain_row, row, row_link},
    ui::Rustgram,
};
use base64::{Engine, prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD}};
use gpui::{AnyElement, Context, Div, FontWeight, Window, div, prelude::*, px};
use serde_json::Value;
use std::sync::OnceLock;
use tdlib_rs::{enums, functions, types};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND, NTE_USER_CANCELLED},
        Networking::WindowsWebServices::*,
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{HRESULT, HSTRING, PCSTR, PCWSTR, s, w},
};

/// For whom the keys are: SerializeClientData
const ORIGIN: &str = "https://telegram.org";
/// kDefaultTimeout, and as long as Windows is let wait at most
const USUAL: u32 = 60_000;
const LONGEST: u32 = 600_000;

/// What Telegram asks for when a key is made
#[derive(Debug, PartialEq)]
pub struct Making {
    site: (String, String),
    user: (Vec<u8>, String, String),
    challenge: Vec<u8>,
    kinds: Vec<i32>,
    timeout: u32,
}

/// What it asks for when somebody signs in
#[derive(Debug, PartialEq)]
pub struct Entering {
    site: String,
    challenge: Vec<u8>,
    allowed: Vec<Vec<u8>>,
    verify: u32,
    timeout: u32,
}

/// What the key has answered. None of it is ever printed: there is no Debug.
pub struct Made {
    pub client: String,
    pub object: String,
}

pub struct Entered {
    pub id: String,
    pub client: String,
    pub data: String,
    pub signature: String,
    pub user: String,
}

/// Why there is no answer
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    /// The user has closed the window: nothing is said about that.
    Cancelled,
    Failed,
}

/// Bytes in the letters of addresses, with or without signs at the end
fn bytes(text: &Value) -> Option<Vec<u8>> {
    let text = text.as_str()?.trim_end_matches('=').replace('+', "-").replace('/', "_");
    BASE64_URL_SAFE_NO_PAD.decode(text).ok().filter(|bytes| !bytes.is_empty())
}

fn root(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok()?.get_mut("publicKey").map(Value::take)
}

fn timeout(root: &Value) -> u32 {
    let asked = root["timeout"].as_u64().filter(|time| *time > 0);
    asked.map_or(USUAL, |time| time.min(LONGEST.into()) as u32)
}

fn words(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(String::from)
}

impl Making {
    /// DeserializeRegisterData
    pub fn read(text: &str) -> Option<Self> {
        let root = root(text)?;
        let (site, user) = (&root["rp"], &root["user"]);
        let kinds = root["pubKeyCredParams"].as_array()?.iter();
        let kinds = kinds.filter(|kind| kind["type"] == "public-key").filter_map(|kind| kind["alg"].as_i64());
        let kinds: Vec<i32> = kinds.filter_map(|kind| kind.try_into().ok()).collect();
        let name = words(&user["name"])?;
        Some(Self {
            site: (words(&site["id"])?, words(&site["name"]).unwrap_or_default()),
            user: (bytes(&user["id"])?, name.clone(), words(&user["displayName"]).unwrap_or(name)),
            challenge: bytes(&root["challenge"])?,
            kinds: Some(kinds).filter(|kinds| !kinds.is_empty())?,
            timeout: timeout(&root),
        })
    }
}

impl Entering {
    /// DeserializeLoginData
    pub fn read(text: &str) -> Option<Self> {
        let root = root(text)?;
        let allowed = root["allowCredentials"].as_array().map(Vec::as_slice).unwrap_or_default();
        Some(Self {
            site: words(&root["rpId"])?,
            challenge: bytes(&root["challenge"])?,
            allowed: allowed.iter().filter_map(|key| bytes(&key["id"])).collect(),
            verify: match root["userVerification"].as_str() {
                Some("required") => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
                Some("preferred") => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED,
                _ => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_DISCOURAGED,
            },
            timeout: timeout(&root),
        })
    }
}

/// SerializeClientDataCreate and SerializeClientDataGet: what the key signs.
/// Telegram compares it letter by letter, so its parts stand in this order.
fn client(kind: &str, challenge: &[u8]) -> String {
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(challenge);
    format!(r#"{{"challenge":"{challenge}","crossOrigin":false,"origin":"{ORIGIN}","type":"webauthn.{kind}"}}"#)
}

impl Entered {
    /// Passkeys::login: whose key it is stands in it as `dc:user`.
    fn new(client: String, [id, data, signature, user]: [&[u8]; 4]) -> Option<Self> {
        let (center, owner) = std::str::from_utf8(user).ok()?.split_once(':')?;
        // kDcShift: a center has a small number.
        let known = center.parse().is_ok_and(|center| (1..10_000).contains(&center));
        if !known || owner.is_empty() || owner.contains(':') || id.is_empty() || signature.is_empty() {
            return None;
        }
        Some(Self {
            id: BASE64_URL_SAFE_NO_PAD.encode(id),
            client,
            data: BASE64_STANDARD.encode(data),
            signature: BASE64_STANDARD.encode(signature),
            user: BASE64_STANDARD.encode(user),
        })
    }
}

type Make = unsafe extern "system" fn(
    HWND,
    *const WEBAUTHN_RP_ENTITY_INFORMATION,
    *const WEBAUTHN_USER_ENTITY_INFORMATION,
    *const WEBAUTHN_COSE_CREDENTIAL_PARAMETERS,
    *const WEBAUTHN_CLIENT_DATA,
    *const WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS,
    *mut *mut WEBAUTHN_CREDENTIAL_ATTESTATION,
) -> HRESULT;
type Get = unsafe extern "system" fn(
    HWND,
    PCWSTR,
    *const WEBAUTHN_CLIENT_DATA,
    *const WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS,
    *mut *mut WEBAUTHN_ASSERTION,
) -> HRESULT;

type Free<T> = unsafe extern "system" fn(*const T);
/// What GetProcAddress gives for any of them
type Found = unsafe extern "system" fn() -> isize;

/// The functions of webauthn.dll. An old Windows does not have it, so it is
/// looked for by name and not linked.
struct Library {
    make: Make,
    free_made: Free<WEBAUTHN_CREDENTIAL_ATTESTATION>,
    get: Get,
    free_got: Free<WEBAUTHN_ASSERTION>,
}

fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            // SAFETY: only the folder of Windows is looked through, and the
            // library is never let go, so its functions stay where they are.
            // Their types are those of webauthn.h.
            unsafe {
                let library = LoadLibraryExW(w!("webauthn.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                let find = |name: PCSTR| GetProcAddress(library, name);
                Some(Library {
                    make: std::mem::transmute::<Found, Make>(find(s!("WebAuthNAuthenticatorMakeCredential"))?),
                    free_made: std::mem::transmute::<Found, Free<_>>(find(s!("WebAuthNFreeCredentialAttestation"))?),
                    get: std::mem::transmute::<Found, Get>(find(s!("WebAuthNAuthenticatorGetAssertion"))?),
                    free_got: std::mem::transmute::<Found, Free<_>>(find(s!("WebAuthNFreeAssertion"))?),
                })
            }
        })
        .as_ref()
}

/// Whether this Windows knows passkeys. This shows nothing.
pub fn there() -> bool {
    library().is_some()
}

fn trouble(said: HRESULT) -> Trouble {
    // NativeCancelled
    if said == NTE_USER_CANCELLED || said == ERROR_CANCELLED.to_hresult() {
        return Trouble::Cancelled;
    }
    // The number of the mistake and nothing of the key
    eprintln!("webauthn: {:#x}", said.0);
    Trouble::Failed
}

fn said(client: &str) -> WEBAUTHN_CLIENT_DATA {
    WEBAUTHN_CLIENT_DATA {
        dwVersion: WEBAUTHN_CLIENT_DATA_CURRENT_VERSION,
        cbClientDataJSON: client.len() as u32,
        pbClientDataJSON: client.as_ptr().cast_mut(),
        pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
    }
}

/// # Safety
/// `at` has to point to that many bytes, or there have to be none.
unsafe fn part<'a>(at: *const u8, length: u32) -> &'a [u8] {
    match at.is_null() || length == 0 {
        true => &[],
        // SAFETY: said above
        false => unsafe { std::slice::from_raw_parts(at, length as usize) },
    }
}

/// Lets Windows make a key: RegisterViaNative. It waits for the user, so it
/// must not run where the program draws.
pub fn make(asked: &Making, window: isize) -> Result<Made, Trouble> {
    let library = library().ok_or(Trouble::Failed)?;
    let text = |text: &str| HSTRING::from(text);
    let (id, name) = (text(&asked.site.0), text(&asked.site.1));
    let (login, shown) = (text(&asked.user.1), text(&asked.user.2));
    let site = WEBAUTHN_RP_ENTITY_INFORMATION {
        dwVersion: WEBAUTHN_RP_ENTITY_INFORMATION_CURRENT_VERSION,
        pwszId: PCWSTR(id.as_ptr()),
        pwszName: PCWSTR(name.as_ptr()),
        ..Default::default()
    };
    let user = WEBAUTHN_USER_ENTITY_INFORMATION {
        dwVersion: WEBAUTHN_USER_ENTITY_INFORMATION_CURRENT_VERSION,
        cbId: asked.user.0.len() as u32,
        pbId: asked.user.0.as_ptr().cast_mut(),
        pwszName: PCWSTR(login.as_ptr()),
        pwszDisplayName: PCWSTR(shown.as_ptr()),
        ..Default::default()
    };
    let kinds = asked.kinds.iter().map(|kind| WEBAUTHN_COSE_CREDENTIAL_PARAMETER {
        dwVersion: WEBAUTHN_COSE_CREDENTIAL_PARAMETER_CURRENT_VERSION,
        pwszCredentialType: w!("public-key"),
        lAlg: *kind,
    });
    let mut kinds: Vec<_> = kinds.collect();
    let kinds = WEBAUTHN_COSE_CREDENTIAL_PARAMETERS {
        cCredentialParameters: kinds.len() as u32,
        pCredentialParameters: kinds.as_mut_ptr(),
    };
    let client = client("create", &asked.challenge);
    let options = WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS {
        // The fourth one has bPreferResidentKey, and Windows 11 knows it.
        dwVersion: 4,
        dwTimeoutMilliseconds: asked.timeout,
        dwAuthenticatorAttachment: WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY,
        dwUserVerificationRequirement: WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED,
        dwAttestationConveyancePreference: WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE,
        bPreferResidentKey: true.into(),
        ..Default::default()
    };
    let mut made = std::ptr::null_mut();
    // SAFETY: everything that is pointed to lives until the call is over, the
    // lengths are those of the arrays, and Windows only reads them. What it
    // gives is copied before it is freed, once.
    unsafe {
        let said = (library.make)(HWND(window as *mut _), &site, &user, &kinds, &said(&client), &options, &mut made);
        if said.is_err() || made.is_null() {
            return Err(trouble(said));
        }
        // An older Windows gives less than the whole structure, so there is no
        // reference to it. All have the fields of the first version.
        let object = BASE64_STANDARD.encode(part((*made).pbAttestationObject, (*made).cbAttestationObject));
        (library.free_made)(made);
        match object.is_empty() {
            true => Err(Trouble::Failed),
            false => Ok(Made { client, object }),
        }
    }
}

/// Lets Windows ask for a key: LoginViaNative. It waits for the user too.
pub fn enter(asked: &Entering, window: isize) -> Result<Entered, Trouble> {
    let library = library().ok_or(Trouble::Failed)?;
    let site = HSTRING::from(asked.site.as_str());
    let client = client("get", &asked.challenge);
    let allowed = asked.allowed.iter().map(|id| WEBAUTHN_CREDENTIAL {
        dwVersion: WEBAUTHN_CREDENTIAL_CURRENT_VERSION,
        cbId: id.len() as u32,
        pbId: id.as_ptr().cast_mut(),
        pwszCredentialType: w!("public-key"),
    });
    let mut allowed: Vec<_> = allowed.collect();
    let options = WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS {
        // The fourth one is what Windows 10 knows too. Nothing newer is used.
        dwVersion: 4,
        dwTimeoutMilliseconds: asked.timeout,
        CredentialList: WEBAUTHN_CREDENTIALS {
            cCredentials: allowed.len() as u32,
            pCredentials: if allowed.is_empty() { std::ptr::null_mut() } else { allowed.as_mut_ptr() },
        },
        dwUserVerificationRequirement: asked.verify,
        ..Default::default()
    };
    let mut got = std::ptr::null_mut();
    // SAFETY: as in `make`
    unsafe {
        let said = (library.get)(HWND(window as *mut _), PCWSTR(site.as_ptr()), &said(&client), &options, &mut got);
        if said.is_err() || got.is_null() {
            return Err(trouble(said));
        }
        let entered = Entered::new(client, [
            part((*got).Credential.pbId, (*got).Credential.cbId),
            part((*got).pbAuthenticatorData, (*got).cbAuthenticatorData),
            part((*got).pbSignature, (*got).cbSignature),
            part((*got).pbUserId, (*got).cbUserId),
        ]);
        (library.free_got)(got);
        entered.ok_or(Trouble::Failed)
    }
}

/// What Telegram and Windows say on the way, in one line for the user
fn failure(making: bool, trouble: Trouble) -> Option<&'static str> {
    match (trouble, making) {
        (Trouble::Cancelled, _) => None,
        (_, true) => Some(t("lng_passkey_error_register")),
        (_, false) => Some(t("lng_passkey_error_login")),
    }
}

/// The name of a key, or a word for one that has none
fn named(key: &types::Passkey) -> &str {
    if key.name.is_empty() { t("lng_settings_passkey_unknown") } else { &key.name }
}

async fn ask_to_enter(client: i32, window: isize, cx: &gpui::AsyncApp) -> Result<(), Trouble> {
    let said = |error: types::Error| {
        eprintln!("TDLib: {} {}", error.code, error.message);
        Trouble::Failed
    };
    let enums::Text::Text(asked) = functions::get_authentication_passkey_parameters(client).await.map_err(said)?;
    let asked = Entering::read(&asked.text).ok_or(Trouble::Failed)?;
    let key = cx.background_executor().spawn(async move { enter(&asked, window) }).await?;
    functions::check_authentication_passkey(key.id, key.client, key.data, key.signature, key.user, client)
        .await
        .map_err(said)
}

async fn ask_to_make(client: i32, window: isize, cx: &gpui::AsyncApp) -> Result<types::Passkey, Trouble> {
    let said = |error: types::Error| {
        eprintln!("TDLib: {} {}", error.code, error.message);
        Trouble::Failed
    };
    let enums::Text::Text(asked) = functions::get_passkey_parameters(client).await.map_err(said)?;
    let asked = Making::read(&asked.text).ok_or(Trouble::Failed)?;
    let key = cx.background_executor().spawn(async move { make(&asked, window) }).await?;
    let enums::Passkey::Passkey(key) = functions::add_login_passkey(key.client, key.object, client).await.map_err(said)?;
    Ok(key)
}

impl Rustgram {
    /// Whether the way in with a passkey is offered. The example shows it
    /// too, and never asks Windows.
    pub fn passkeys_there(&self) -> bool {
        self.client().is_none() || there()
    }

    /// QrWidget: signing in with a key that Windows keeps
    pub fn enter_by_passkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return self.notify_user(t("own_in_the_example_windows").into(), cx);
        };
        let Some(handle) = hidden::handle(window).filter(|_| !hidden::on() && !self.safety.passkey_busy) else { return };
        self.safety.passkey_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = ask_to_enter(client, handle, cx).await;
            let _ = this.update(cx, |this, cx| {
                this.safety.passkey_busy = false;
                // The next step comes as an update.
                if let Some(text) = result.err().and_then(|trouble| failure(false, trouble)) {
                    this.notify_user(text.into(), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The button of the box that tells what a passkey is
    pub fn passkey_make(&mut self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let now = crate::telegram::model::now() as i32;
            let key = types::Passkey { id: "new".into(), name: "Windows Hello".into(), addition_date: now, ..Default::default() };
            self.safety.passkeys.get_or_insert_default().push(key);
            return self.safety_result(number, Ok(""), window, cx);
        };
        let handle = hidden::handle(window).filter(|_| !hidden::on() && there());
        let Some(handle) = handle else { return self.close_dialog(window, cx) };
        self.safety_wait(cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = ask_to_make(client, handle, cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let result = match result {
                    Ok(key) => {
                        this.safety.passkeys.get_or_insert_default().push(key);
                        Ok("")
                    }
                    // Nothing is said of a window that the user has closed.
                    Err(trouble) => Err(failure(true, trouble).unwrap_or_default().into()),
                };
                this.safety_result(number, result, window, cx)
            });
        })
        .detach();
    }

    pub fn load_passkeys(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let day = crate::telegram::model::now() as i32 - 86_400;
            self.safety.passkeys.get_or_insert_with(|| {
                let key = |id: &str, name: &str, last_usage_date| types::Passkey {
                    id: id.into(),
                    name: name.into(),
                    addition_date: day - 20 * 86_400,
                    last_usage_date,
                    ..Default::default()
                };
                vec![key("1", "Windows Hello", day), key("2", "", 0)]
            });
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_login_passkeys(client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(enums::Passkeys::Passkeys(found)) => {
                    this.safety.passkeys = Some(found.passkeys);
                    cx.notify();
                }
                Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
            });
        })
        .detach();
    }

    /// The row of the page about privacy. Without a key it leads to the box
    /// that offers one.
    pub fn passkeys_row(
        &self,
        open: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let keys = self.safety.passkeys.as_ref();
        let none = keys.is_some_and(Vec::is_empty);
        if none && !self.passkeys_there() {
            return None;
        }
        let value = match keys.map(Vec::as_slice) {
            None => "...".to_string(),
            Some([]) => t("own_off_2").into(),
            Some([key]) => named(key).into(),
            Some(keys) => keys.len().to_string(),
        };
        let row = row("privacy-passkeys", t("lng_settings_passkeys_title"), value);
        let row = row.on_click(cx.listener(move |this, _, window, cx| match none {
            true => this.safety_ask(What::NoPasskeys, window, cx),
            false => open(this, window, cx),
        }));
        Some(row.into_any_element())
    }

    pub fn passkeys_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // passkeysAccountPasskeysMax of the reference when Telegram says nothing
        const MOST: usize = 5;
        let about = note(t("lng_settings_passkeys_about")).pt(px(14.));
        let mut page = vec![about.into_any_element()];
        let Some(keys) = &self.safety.passkeys else {
            page.push(note(t("own_loading")).into_any_element());
            return page;
        };
        for key in keys {
            let (words, date) = match key.last_usage_date {
                0 => ("lng_settings_passkeys_created", key.addition_date),
                date => ("lng_settings_passkeys_last_used", date),
            };
            let about = tf(words, &[("date", &full_date(date.into()))]);
            let (id, name) = (key.id.clone(), key.name.clone());
            let delete = row_link(t("lng_proxy_menu_delete"), cx.listener(move |this, _, window, cx| {
                this.safety_ask(What::DropPasskey { id: id.clone(), name: name.clone() }, window, cx)
            }));
            let words = div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(crate::kit::emoji::text(named(key))))
                .child(div().truncate().text_color(c("windowSubTextFg")).child(about));
            let row = plain_row(format!("passkey-{}", key.id))
                .min_h(px(56.))
                .py(px(4.))
                .pl(px(60.))
                .cursor_default()
                .child(icon("menu_permissions", c("windowBgActive"), scale).absolute().left(px(20.)).top(px(16.)))
                .child(words)
                .child(delete);
            page.push(row.into_any_element());
        }
        page.push(gap().into_any_element());
        if keys.len() < MOST && self.passkeys_there() {
            let add = plain_row("passkey-add")
                .pl(px(60.))
                .text_color(c("lightButtonFg"))
                .child(icon("menu_permissions", c("windowBgActive"), scale).absolute().left(px(20.)).top(px(8.)))
                .child(t("lng_settings_passkeys_button"))
                .on_click(cx.listener(|this, _, window, cx| this.safety_ask(What::NoPasskeys, window, cx)));
            page.push(add.into_any_element());
        }
        let link = tf("lng_channel_earn_about_link", &[("emoji", "\u{203a}")]);
        let words = tf("lng_settings_passkeys_button_about", &[("link", &link)]);
        let more = note_link("passkey-more", words, &link, cx.listener(|this, _, window, cx| {
            this.safety_ask(What::NoPasskeys, window, cx)
        }));
        page.push(more.into_any_element());
        page
    }

    /// PasskeysNoneBox. `there` is whether this Windows can make one.
    pub fn no_passkeys(&self, there: bool, scale: f32) -> Div {
        let entries = [
            ("menu_permissions", "lng_settings_passkeys_none_info1_title", "lng_settings_passkeys_none_info1_about"),
            ("menu_passcode_winhello", "lng_settings_passkeys_none_info2_title", "lng_settings_passkeys_none_info2_about"),
            ("menu_lock", "lng_settings_passkeys_none_info3_title", "lng_settings_passkeys_none_info3_about"),
        ];
        let entries = entries.map(|(name, title, about)| {
            let words = div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t(title)))
                .child(div().text_color(c("windowSubTextFg")).child(t(about)));
            div().flex().gap(px(16.)).mt(px(14.)).line_height(px(20.)).child(icon(name, c("boxTextFg"), scale)).child(words)
        });
        // The picture of the reference moves; a still icon stands for it.
        let face = div()
            .size(px(72.))
            .rounded_full()
            .bg(c("windowBgActive"))
            .flex()
            .items_center()
            .justify_center()
            .child(icon("menu_permissions", c("windowFgActive"), scale * 40. / 24.).size(px(40.)));
        let title = div().mt(px(14.)).text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(c("boxTitleFg"));
        let about = div().mt(px(6.)).text_center().line_height(px(20.));
        div()
            .child(div().flex().justify_center().child(face))
            .child(div().flex().justify_center().child(title.child(t("lng_settings_passkeys_none_title"))))
            .child(about.child(t("lng_settings_passkeys_none_about")))
            .children(entries)
            .when(!there, |el| {
                let words = t("lng_settings_passkeys_none_button_unsupported");
                el.child(div().mt(px(14.)).text_center().text_color(c("attentionButtonFg")).child(words))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAKE: &str = r#"{"publicKey":{"rp":{"id":"telegram.org","name":"Telegram"},
        "user":{"id":"MjoxMjM0NQ==","name":"+7 999","displayName":"Anna"},
        "challenge":"-_8AAQ","timeout":120000,
        "pubKeyCredParams":[{"type":"public-key","alg":-7},{"type":"other","alg":1},{"type":"public-key","alg":-257}]}}"#;

    #[test]
    fn what_telegram_asks_for_is_read() {
        let asked = Making::read(MAKE).unwrap();
        assert_eq!(asked.site, ("telegram.org".into(), "Telegram".into()));
        assert_eq!(asked.user, (b"2:12345".to_vec(), "+7 999".into(), "Anna".into()));
        assert_eq!((asked.challenge, asked.kinds, asked.timeout), (vec![0xfb, 0xff, 0, 1], vec![-7, -257], 120_000));
        let asked = Entering::read(
            r#"{"publicKey":{"challenge":"-_8AAQ==","rpId":"telegram.org","userVerification":"required",
            "allowCredentials":[{"id":"AQID","type":"public-key"},{"type":"public-key"}]}}"#,
        );
        let asked = asked.unwrap();
        assert_eq!((asked.challenge, asked.allowed, asked.timeout), (vec![0xfb, 0xff, 0, 1], vec![vec![1, 2, 3]], USUAL));
        assert_eq!(asked.verify, WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED);
        // Without what a key needs nothing is asked of Windows.
        for part in ["telegram.org", "MjoxMjM0NQ==", "-_8AAQ", "public-key", "publicKey", "+7 999"] {
            assert_eq!(Making::read(&MAKE.replace(part, "")), None, "{part}");
        }
        for text in ["", "{}", "[]", r#"{"publicKey":7}"#, r#"{"publicKey":{"challenge":"AQ"}}"#] {
            assert_eq!(Entering::read(text), None, "{text}");
        }
        // Nor does it wait for ever.
        assert_eq!(Making::read(&MAKE.replace("120000", "99999999999")).unwrap().timeout, LONGEST);
    }

    #[test]
    fn the_key_signs_what_the_reference_signs() {
        // Compact, by the names of the parts, without signs at the end
        assert_eq!(
            client("get", &[0xfb, 0xff, 0, 1]),
            r#"{"challenge":"-_8AAQ","crossOrigin":false,"origin":"https://telegram.org","type":"webauthn.get"}"#
        );
        assert!(client("create", b"x").ends_with(r#""type":"webauthn.create"}"#));
    }

    #[test]
    fn an_answer_without_its_owner_is_not_sent() {
        let answer = |id: &[u8], user: &[u8]| Entered::new("{}".into(), [id, b"data", b"sign", user]);
        let right = answer(&[0xfb, 0xff], b"2:12345").unwrap();
        // The id goes in the letters of addresses, the rest as TDLib takes bytes.
        assert_eq!((right.id.as_str(), right.user.as_str()), ("-_8", "MjoxMjM0NQ=="));
        for user in [&b""[..], b"12345", b"0:1", b"-2:1", b"x:1", b"2:", b"2:1:3", b"10000:1", &[0xff, b':', 1]] {
            assert!(answer(&[1], user).is_none(), "{user:?}");
        }
        assert!(answer(&[], b"2:12345").is_none());
    }

    #[test]
    fn a_window_that_was_closed_is_no_mistake() {
        assert_eq!(trouble(NTE_USER_CANCELLED), Trouble::Cancelled);
        assert_eq!(trouble(HRESULT(0x800704C7_u32 as i32)), Trouble::Cancelled);
        assert_eq!(trouble(HRESULT(0x80090027_u32 as i32)), Trouble::Failed);
        assert_eq!(failure(true, Trouble::Cancelled), None);
        assert_ne!(failure(true, Trouble::Failed), failure(false, Trouble::Failed));
    }
}
