//! A card that is typed here, for the two payment providers that have no page
//! of their own to open: TDLib gives only a key for Stripe and SmartGlocal, as
//! Telegram gives it to Telegram Desktop. The numbers go straight to the
//! provider, which gives a token for them, and the bot gets the token.
//!
//! What was typed is never written to the disk, to the log or into the words
//! of an error, and nothing here can be printed: none of it has `Debug`.
//! payments/stripe/*.cpp, payments/smartglocal/*.cpp, payments_edit_card.cpp

use serde_json::{Value, json};
use std::ffi::c_void;
use tdlib_rs::enums::PaymentProvider;

/// Who takes the numbers, and what is asked besides them
#[derive(Clone, PartialEq)]
pub enum Taker {
    Stripe { key: String, country: bool, zip: bool, name: bool },
    SmartGlocal { token: String, url: String },
}

impl Taker {
    pub fn of(provider: &PaymentProvider) -> Option<Self> {
        match provider {
            PaymentProvider::Stripe(stripe) => Some(Self::Stripe {
                key: stripe.publishable_key.clone(),
                country: stripe.need_country,
                zip: stripe.need_postal_code,
                name: stripe.need_cardholder_name,
            }),
            PaymentProvider::SmartGlocal(smart) => {
                Some(Self::SmartGlocal { token: smart.public_token.clone(), url: smart.tokenize_url.clone() })
            }
            PaymentProvider::Other(_) => None,
        }
    }

    /// Whether the country, the postcode and the name are asked for
    pub fn wants(&self) -> [bool; 3] {
        match self {
            Self::Stripe { country, zip, name, .. } => [*country, *zip, *name],
            Self::SmartGlocal { .. } => [false; 3],
        }
    }
}

/// What was typed, checked
pub struct Card {
    pub number: String,
    pub month: u32,
    pub year: u32,
    pub cvc: String,
    pub name: String,
    pub country: String,
    pub zip: String,
}

/// The first numbers of cards, how long such cards are, and whether it is
/// American Express or Diners Club, which are written in another way.
const RANGES: &[(&str, &str, usize)] = &[
    ("34", "34", 15),
    ("37", "37", 15),
    ("30", "30", 16),
    ("36", "36", 14),
    ("38", "39", 16),
    ("60", "60", 16),
    ("64", "65", 16),
    ("35", "35", 16),
    ("50", "59", 16),
    ("22", "27", 16),
    ("67", "67", 16),
    ("62", "62", 16),
    ("81", "81", 16),
    ("40", "49", 16),
];

pub fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// How long a card that begins so is, once that is clear
fn length(digits: &str) -> Option<usize> {
    let begin = digits.get(..2)?;
    RANGES.iter().find(|(low, high, _)| (*low..=*high).contains(&begin)).map(|(.., length)| *length)
}

/// IsValidLuhn
fn is_luhn(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, digit)| match u32::from(digit - b'0') * (1 + i as u32 % 2) {
            twice @ 10.. => twice - 9,
            digit => digit,
        })
        .sum();
    sum.is_multiple_of(10)
}

/// ValidateCard: thirteen digits and more, as some old cards of Visa have
pub fn is_number(text: &str) -> bool {
    let digits = digits(text);
    (13..=19).contains(&digits.len()) && is_luhn(&digits)
}

/// ValidateCvc
pub fn cvc_fits(number: &str, cvc: &str) -> bool {
    let number = digits(number);
    let long = length(&number).is_none_or(|length| length == 15);
    cvc.chars().all(|ch| ch.is_ascii_digit()) && (3..=if long { 4 } else { 3 }).contains(&cvc.len())
}

/// ValidateExpireDate: the month and year on a card that is still good in
/// `now`, the month and year of today
pub fn expiry(text: &str, now: (u32, u32)) -> Option<(u32, u32)> {
    let mut digits = digits(text);
    if digits.starts_with(|first: char| first > '1') {
        digits.insert(0, '0');
    }
    if digits.len() != 4 {
        return None;
    }
    let month: u32 = digits[..2].parse().ok()?;
    let year = 2000 + digits[2..].parse::<u32>().ok()?;
    ((1..=12).contains(&month) && (year, month) >= (now.1, now.0)).then_some((month, year))
}

/// The number as it stands on the card, or the date with its line, and where
/// the cursor is then. Only digits count: CardNumberFormat.
pub fn written(text: &str, cursor: usize, date: bool) -> (String, usize) {
    let mut before = text.get(..cursor).map_or(0, |part| digits(part).len());
    let mut digits = digits(text);
    // PostprocessExpireDateValidateResult: no month begins so
    if date && digits.starts_with(|first: char| first > '1') {
        digits.insert(0, '0');
        before += 1;
    }
    let groups: &[usize] = match length(&digits) {
        _ if date => &[2, 2],
        Some(14) => &[4, 6, 4],
        Some(15) => &[4, 6, 5],
        _ => &[4, 4, 4, 4, 3],
    };
    digits.truncate(groups.iter().sum());
    let (mut made, mut at) = (String::new(), 0);
    let (mut left, mut groups) = (0, groups.iter());
    for (i, digit) in digits.chars().enumerate() {
        if left == 0 {
            if i > 0 {
                made.push(if date { '/' } else { ' ' });
            }
            left = groups.next().copied().unwrap_or(usize::MAX);
        }
        left -= 1;
        made.push(digit);
        if i + 1 == before {
            at = made.len();
        }
    }
    let at = if before > digits.len() { made.len() } else { at };
    (made, at)
}

/// What is sent to a provider, always by HTTPS
struct Call {
    host: String,
    port: u16,
    secure: bool,
    path: String,
    headers: String,
    body: String,
}

/// QUrl::toPercentEncoding
fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// The keys of the bot go into a header, where a new line would begin another.
fn is_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|ch| ch.is_ascii_graphic())
}

/// ComputeApiUrl: only the address of SmartGlocal itself is taken.
fn smart_host(url: &str) -> Option<&str> {
    let host = url.strip_prefix("https://")?.strip_suffix("/cds/v1/tokenize/card")?;
    let own = host.strip_suffix(".smart-glocal.com")?;
    (!own.is_empty() && own.chars().all(|ch| ch.is_ascii_alphanumeric() || "-.".contains(ch))).then_some(host)
}

fn call(taker: &Taker, card: &Card, test: bool) -> Option<Call> {
    let secure = |host: &str, path: &str, headers: String, body: String| Call {
        host: host.into(),
        port: 443,
        secure: true,
        path: path.into(),
        headers,
        body,
    };
    match taker {
        Taker::Stripe { key, .. } => {
            let (month, year) = (card.month.to_string(), card.year.to_string());
            let fields = [
                ("address_country", &card.country),
                ("address_zip", &card.zip),
                ("cvc", &card.cvc),
                ("exp_month", &month),
                ("exp_year", &year),
                ("name", &card.name),
                ("number", &card.number),
            ];
            let fields = fields.iter().filter(|(_, value)| !value.is_empty());
            let body: Vec<_> = fields.map(|(name, value)| format!("card%5B{name}%5D={}", encoded(value))).collect();
            let agent = r#"{"bindings_version":"9.1.0","lang":"objective-c"}"#;
            let headers = format!(
                "Content-Type: application/x-www-form-urlencoded\r\nX-Stripe-User-Agent: {agent}\r\n\
                 Stripe-Version: 2015-10-12\r\nAuthorization: Bearer {key}\r\n",
            );
            is_key(key).then(|| secure("api.stripe.com", "/v1/tokens", headers, body.join("&")))
        }
        Taker::SmartGlocal { token, url } => {
            let host = smart_host(url)
                .unwrap_or(if test { "tgb-playground.smart-glocal.com" } else { "tgb.smart-glocal.com" });
            let body = json!({ "card": {
                "number": card.number,
                "expiration_month": format!("{:02}", card.month),
                "expiration_year": format!("{:02}", card.year % 100),
                "security_code": card.cvc,
            } });
            let headers = format!("Content-Type: application/json\r\nX-PUBLIC-TOKEN: {token}\r\n");
            is_key(token).then(|| secure(host, "/cds/v1/tokenize/card", headers, body.to_string()))
        }
    }
}

/// Why there is no token
#[derive(Debug, PartialEq)]
pub enum Wrong {
    Number,
    Date,
    Cvc,
    Declined,
    /// The provider could not be asked, or has said something else.
    Failed,
}

/// The name of the card and what the bot gets for it
fn answer(taker: &Taker, status: u32, body: &[u8]) -> Result<(String, String), Wrong> {
    let found: Value = serde_json::from_slice(body).map_err(|_| Wrong::Failed)?;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let title = |brand: String, last: &str| {
        let brand = if brand.is_empty() { "Card".into() } else { brand };
        if last.len() == 4 { format!("{brand} *{last}") } else { brand }
    };
    let (token, name) = match taker {
        Taker::Stripe { .. } => {
            if let Some(error) = found.get("error") {
                return Err(match text(&error["code"]).as_str() {
                    "incorrect_number" | "invalid_number" => Wrong::Number,
                    "invalid_expiry_month" | "invalid_expiry_year" | "expired_card" => Wrong::Date,
                    "invalid_cvc" | "incorrect_cvc" => Wrong::Cvc,
                    "card_declined" => Wrong::Declined,
                    _ => Wrong::Failed,
                });
            }
            let card = &found["card"];
            (text(&found["id"]), title(text(&card["brand"]), &digits(&text(&card["last4"]))))
        }
        Taker::SmartGlocal { .. } => {
            if found["status"] != "ok" {
                return Err(Wrong::Failed);
            }
            let info = &found["data"]["info"];
            let masked = text(&info["masked_card_number"]);
            let last: String = masked.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
            (text(&found["data"]["token"]), title(text(&info["card_network"]), &digits(&last)))
        }
    };
    if status != 200 || token.is_empty() {
        return Err(Wrong::Failed);
    }
    let data = match taker {
        Taker::Stripe { .. } => json!({ "type": "card", "id": token }),
        Taker::SmartGlocal { .. } => json!({ "token": token, "type": "card" }),
    };
    Ok((name, data.to_string()))
}

/// Gives the numbers to the provider. It has to run on a thread of its own.
/// No money moves here: what comes back can only be used by this bot.
pub fn token(taker: &Taker, card: Card, test: bool) -> Result<(String, String), Wrong> {
    let call = call(taker, &card, test).ok_or(Wrong::Failed)?;
    let (status, body) = send(&call).ok_or(Wrong::Failed)?;
    answer(taker, status, &body)
}

type Handle = *mut c_void;
windows_core::link!("winhttp.dll" "system" fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> Handle);
windows_core::link!("winhttp.dll" "system" fn WinHttpConnect(session: Handle, host: *const u16, port: u16, reserved: u32) -> Handle);
windows_core::link!("winhttp.dll" "system" fn WinHttpOpenRequest(connection: Handle, verb: *const u16, path: *const u16, version: *const u16, referrer: *const u16, types: *const *const u16, flags: u32) -> Handle);
windows_core::link!("winhttp.dll" "system" fn WinHttpSetOption(handle: Handle, option: u32, value: *const c_void, size: u32) -> i32);
windows_core::link!("winhttp.dll" "system" fn WinHttpSendRequest(request: Handle, headers: *const u16, length: u32, body: *const c_void, size: u32, total: u32, context: usize) -> i32);
windows_core::link!("winhttp.dll" "system" fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32);
windows_core::link!("winhttp.dll" "system" fn WinHttpQueryHeaders(request: Handle, level: u32, name: *const u16, value: *mut c_void, size: *mut u32, index: *mut u32) -> i32);
windows_core::link!("winhttp.dll" "system" fn WinHttpReadData(request: Handle, buffer: *mut c_void, size: u32, read: *mut u32) -> i32);
windows_core::link!("winhttp.dll" "system" fn WinHttpCloseHandle(handle: Handle) -> i32);

struct Open(Handle);

impl Open {
    fn new(handle: Handle) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP and is closed only here.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// One POST by the HTTP of Windows, which checks the certificate. It does not
/// follow the site to another address.
fn send(call: &Call) -> Option<(u32, Vec<u8>)> {
    const AUTOMATIC_PROXY: u32 = 4;
    const SECURE: u32 = 0x0080_0000;
    const REDIRECT_POLICY: u32 = 88;
    const STATUS_AS_NUMBER: u32 = 19 | 0x2000_0000;
    /// No answer about a card is longer.
    const MOST: usize = 256 << 10;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (none, never) = (std::ptr::null(), 0u32);
    let (host, path, headers) = (wide(&call.host), wide(&call.path), wide(&call.headers));
    let size = u32::try_from(call.body.len()).ok()?;
    // SAFETY: every pointer is to something that lives until the end of this
    // function, the sizes are theirs, and the handles are closed in the order
    // in which WinHTTP wants it: the last one first.
    unsafe {
        let session = Open::new(WinHttpOpen(wide("Rustgram").as_ptr(), AUTOMATIC_PROXY, none, none, 0))?;
        let connection = Open::new(WinHttpConnect(session.0, host.as_ptr(), call.port, 0))?;
        let flags = if call.secure { SECURE } else { 0 };
        let request = Open::new(WinHttpOpenRequest(
            connection.0,
            wide("POST").as_ptr(),
            path.as_ptr(),
            none,
            none,
            std::ptr::null(),
            flags,
        ))?;
        let stays = WinHttpSetOption(request.0, REDIRECT_POLICY, (&raw const never).cast(), 4) != 0;
        let sent = stays
            && WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, call.body.as_ptr().cast(), size, size, 0) != 0
            && WinHttpReceiveResponse(request.0, std::ptr::null_mut()) != 0;
        if !sent {
            return None;
        }
        let (mut status, mut length) = (0u32, 4u32);
        let known = WinHttpQueryHeaders(
            request.0,
            STATUS_AS_NUMBER,
            none,
            (&raw mut status).cast(),
            &mut length,
            std::ptr::null_mut(),
        );
        if known == 0 {
            return None;
        }
        let mut body = Vec::new();
        let mut part = [0u8; 8192];
        loop {
            let mut read = 0;
            if WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read) == 0 {
                return None;
            }
            if read == 0 {
                return Some((status, body));
            }
            body.extend_from_slice(&part[..read as usize]);
            if body.len() > MOST {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn stripe() -> Taker {
        Taker::Stripe { key: "pk_test_1".into(), country: true, zip: true, name: true }
    }

    fn card() -> Card {
        Card {
            number: "4242424242424242".into(),
            month: 4,
            year: 2030,
            cvc: "123".into(),
            name: "A & B".into(),
            country: "GB".into(),
            zip: String::new(),
        }
    }

    #[test]
    fn cards_are_checked_as_telegram_desktop_checks_them() {
        // The numbers that Stripe has published for tests
        for number in ["4242 4242 4242 4242", "378282246310005", "5555555555554444", "36227206271667", "4222222222222"] {
            assert!(is_number(number), "{number}");
        }
        for number in ["", "4242424242424241", "42424242", "0000"] {
            assert!(!is_number(number), "{number}");
        }
        assert!(cvc_fits("4242", "123") && !cvc_fits("4242", "1234") && cvc_fits("3782", "1234") && !cvc_fits("4242", "12a"));
        let now = (12, 2026);
        assert_eq!(expiry("12/26", now), Some((12, 2026)));
        assert_eq!(expiry("4/30", now), Some((4, 2030)));
        assert_eq!((expiry("11/26", now), expiry("13/30", now), expiry("1230", now)), (None, None, Some((12, 2030))));
        assert_eq!(expiry("04/2030", now), None);
    }

    #[test]
    fn numbers_are_written_in_groups_around_the_cursor() {
        assert_eq!(written("42424", 5, false), ("4242 4".into(), 6));
        assert_eq!(written("4242 4", 6, false), ("4242 4".into(), 6));
        // A digit in the middle leaves the cursor behind it.
        assert_eq!(written("41242 4", 2, false), ("4124 24".into(), 2));
        assert_eq!(written("378282246310005", 15, false).0, "3782 822463 10005");
        assert_eq!(written("1230", 4, true), ("12/30".into(), 5));
        assert_eq!(written("12/", 3, true), ("12".into(), 2));
        assert_eq!(written("3", 1, true), ("03".into(), 2));
        assert_eq!(written("0329", 4, true), ("03/29".into(), 5));
        assert_eq!(written("329", 3, true), ("03/29".into(), 5));
    }

    #[test]
    fn only_the_provider_gets_the_numbers() {
        let body = call(&stripe(), &card(), true).unwrap();
        assert!((body.host.as_str(), body.secure, body.port) == ("api.stripe.com", true, 443));
        assert_eq!(
            body.body,
            "card%5Baddress_country%5D=GB&card%5Bcvc%5D=123&card%5Bexp_month%5D=4&card%5Bexp_year%5D=2030\
             &card%5Bname%5D=A%20%26%20B&card%5Bnumber%5D=4242424242424242"
        );
        let smart = |url: &str| Taker::SmartGlocal { token: "k".into(), url: url.into() };
        let host = |url: &str| call(&smart(url), &card(), false).unwrap().host;
        assert_eq!(host("https://a.smart-glocal.com/cds/v1/tokenize/card"), "a.smart-glocal.com");
        for url in [
            "",
            "http://a.smart-glocal.com/cds/v1/tokenize/card",
            "https://smart-glocal.com.evil.com/cds/v1/tokenize/card",
            "https://evil.com/.smart-glocal.com/cds/v1/tokenize/card",
            "https://me@a.smart-glocal.com/cds/v1/tokenize/card",
            "https://a.smart-glocal.com:81/cds/v1/tokenize/card",
        ] {
            assert_eq!(host(url), "tgb.smart-glocal.com", "{url}");
        }
        // A key that would begin another header is not sent.
        let bad = Taker::Stripe { key: "a\r\nHost: b".into(), country: false, zip: false, name: false };
        assert!(call(&bad, &card(), false).is_none());
    }

    #[test]
    fn answers_become_tokens_or_plain_reasons() {
        let good = br#"{"id":"tok_1","card":{"brand":"Visa","last4":"4242"}}"#;
        let made = answer(&stripe(), 200, good).unwrap();
        assert_eq!(made.0, "Visa *4242");
        assert_eq!(serde_json::from_str::<Value>(&made.1).unwrap(), json!({ "type": "card", "id": "tok_1" }));
        let refused = br#"{"error":{"type":"card_error","code":"incorrect_number","message":"4242"}}"#;
        assert_eq!(answer(&stripe(), 402, refused), Err(Wrong::Number));
        assert_eq!(answer(&stripe(), 200, b"<html>"), Err(Wrong::Failed));
        let smart = Taker::SmartGlocal { token: "k".into(), url: String::new() };
        let good = br#"{"status":"ok","data":{"token":"t","info":{"card_network":"MIR","card_type":"debit","masked_card_number":"22** **** **** 1234"}}}"#;
        assert_eq!(answer(&smart, 200, good).unwrap().0, "MIR *1234");
        assert_eq!(answer(&smart, 200, br#"{"status":"error"}"#), Err(Wrong::Failed));
    }

    /// The whole way through the HTTP of Windows, to a server of this test.
    #[test]
    fn a_request_goes_out_and_its_answer_comes_back() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let heard = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut text = Vec::new();
            let mut part = [0; 1024];
            while !text.ends_with(b"&end") {
                let read = stream.read(&mut part).unwrap();
                text.extend_from_slice(&part[..read]);
            }
            stream.write_all(b"HTTP/1.1 402 No\r\nContent-Length: 5\r\nConnection: close\r\n\r\nwords").unwrap();
            String::from_utf8(text).unwrap()
        });
        let call = Call {
            host: "127.0.0.1".into(),
            port,
            secure: false,
            path: "/v1/tokens".into(),
            headers: "Authorization: Bearer k\r\n".into(),
            body: "a=1&end".into(),
        };
        assert_eq!(send(&call), Some((402, b"words".to_vec())));
        let heard = heard.join().unwrap();
        assert!(heard.starts_with("POST /v1/tokens HTTP/1.1\r\n") && heard.contains("Authorization: Bearer k\r\n"));
    }
}
