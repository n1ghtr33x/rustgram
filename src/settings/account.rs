//! Changing the account itself: its picture, phone number and password, and the
//! people for whom a privacy setting makes an exception.

use crate::kit::lang::say;
use crate::{
    chats::folders::row as person_row,
    media::attach,
    kit::boxes::Dialog,
    kit::emoji,
    kit::field::{field, search},
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    telegram::model::{self, ChatKind},
    media::record::FilmWriter,
    kit::lang::{t, tf, tn},
    settings::window::{
        Access, Exceptions, Glyph, PERIODS, Page, Private, Settings, Wheel, Who, after, danger, gap, head, note, period, row,
        row_link, wheels,
    },
    kit::theme::c,
    ui::{Rustgram, avatar},
    media::video,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathPromptOptions, RenderOnce, ScrollEvent, Window, canvas, div, img, prelude::*, px,
};
use image::{RgbImage, imageops};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, SystemTime},
};
use tdlib_rs::{
    enums::{
        self, AuthenticationCodeType, InputChatPhoto, InputFile, PhoneNumberCodeType,
        UserFullInfo,
    },
    functions, types,
};

/// Telegram keeps profile pictures as squares of this size.
const SIDE: u32 = 640;
/// Smaller ones are refused.
const SMALLEST: u32 = 160;
/// The square in the box
const SHOWN: f32 = 260.;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Choosing the part of a picture. `at` goes from 0 to 1 along both sides.
    Picture {
        /// A group or channel, a contact, or zero for the user
        chat: i64,
        /// Only suggested to the contact
        suggest: bool,
        /// For those from whom the user hides the others
        public: bool,
        path: PathBuf,
        /// The film, when `path` is only its first picture
        film: Option<PathBuf>,
        size: (u32, u32),
        at: (f32, f32),
        /// How many times smaller the part is than the largest one
        zoom: f32,
        /// Where the mouse took it, and `at` then
        grabbed: Option<((f32, f32), (f32, f32))>,
    },
    DropPicture,
    DropPublic,
    Phone,
    /// The code for a new number, or for one whose account somebody wants to
    /// delete: then it only confirms that the user still has the number.
    PhoneCode { phone: String, how: String, keep: bool },
    /// A new password. The old one is asked for if there is one.
    Password { old: bool },
    DropPassword,
    Email,
    EmailCode { pattern: String },
    /// The password is forgotten: a code from the e-mail, then a new password.
    /// `login` when the user is not signed in yet.
    Recover { login: bool, pattern: String },
    Renew { login: bool, code: String },
    /// A place to send to a chat
    Place { chat: i64 },
    /// The passcode of this computer. The old one is asked for if there is one.
    Code { old: bool },
    DropCode,
    /// A button of a bot that needs the password
    Press { chat: i64, message: i64, data: String },
    /// What the user has written down about a contact
    Note { user: i64 },
    /// The name of a tag in «Избранное»
    Tag { kind: crate::telegram::model::ReactionKind },
    /// A group or channel gets another owner
    Give { chat: i64, user: i64 },
    /// The name of a video chat
    Room { room: i32 },
    /// Whether the messages of new chats delete themselves from now on
    Timer { seconds: i32 },
    /// After how long they do
    Period { wheel: Wheel },
    /// The computer is locked when nobody has touched it for so many hours and minutes.
    Away { wheels: [Wheel; 2] },
    /// What this program is
    About,
    /// Before a question to the volunteers
    Support,
    /// The day, the month and the year of one's birth
    Birthday { wheels: [Wheel; 3] },
    /// A kind of chats is turned on or off, though some do not follow it.
    Scope { kind: ChatKind, count: i64 },
    /// All chats of a kind notify as usual again.
    ClearAlerts { kind: ChatKind },
    /// The card of a device. This one can only be looked at.
    Session { id: i64, own: bool },
    /// The name of this device
    Device,
    /// The card of a site
    Site { id: i64 },
    /// The bot of the site can be blocked at the same time.
    LeaveSite { id: i64, domain: String, bot: i64, block: bool },
    /// What bots were told for a purchase is deleted. `sure` once it was
    /// asked about for the second time.
    Forget { shipping: bool, payment: bool, sure: bool },
}

/// A box that stays open until Telegram has agreed.
#[derive(Clone)]
pub struct Form {
    pub step: Step,
    pub fields: Vec<Entity<TextInput>>,
    error: Option<String>,
    busy: bool,
    /// Tells an answer for this box from one for an earlier box
    number: u64,
}

/// The line of a profile with the note
pub const NOTE: &str = "own_a_note_only_you";

enum Outcome {
    Done(&'static str),
    /// More than fits into a toast
    Told(String),
    Next(Step),
    Password(types::PasswordState),
    Bot(types::CallbackQueryAnswer),
}

/// What people and groups are chosen for
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    /// A privacy setting always lets them in, or never.
    Rule(Private, bool),
    /// They see the stories for close friends.
    Friends,
    /// Their messages delete themselves as in new chats.
    Timer,
    /// They do not notify as others of their kind do.
    Alerts(ChatKind),
    /// They become blocked.
    Block,
    /// What is in these chats of one kind always comes by itself, or never.
    Auto(usize, bool),
}

/// The box where people and groups are chosen
#[derive(Clone)]
pub struct Except {
    purpose: Purpose,
    chosen: Exceptions,
    /// Those that were chosen when the box opened stay at the top.
    first: Exceptions,
    pub find: Entity<TextInput>,
}

/// How far a picture can be enlarged.
fn most((w, h): (u32, u32)) -> f32 {
    (w.min(h) as f32 / SMALLEST as f32).clamp(1., 5.)
}

/// The left top corner and the side of the square that is cut out.
fn square((w, h): (u32, u32), at: (f32, f32), zoom: f32) -> (u32, u32, u32) {
    let zoom = zoom.clamp(1., most((w, h)));
    let side = ((w.min(h) as f32 / zoom).round() as u32).clamp(1, w.min(h).max(1));
    let along = |full: u32, at: f32| {
        (((full - side) as f32 * at.clamp(0., 1.)).round() as u32).min(full - side)
    };
    (along(w, at.0), along(h, at.1), side)
}

/// The place that keeps the middle of the part where it is.
fn zoomed((w, h): (u32, u32), at: (f32, f32), from: f32, to: f32) -> (f32, f32) {
    let short = w.min(h) as f32;
    let (old, new) = (short / from, short / to);
    let along = |full: u32, at: f32| {
        let room = full as f32 - new;
        let middle = (full as f32 - old) * at + old / 2.;
        if room < 0.5 { 0.5 } else { ((middle - new / 2.) / room).clamp(0., 1.) }
    };
    (along(w, at.0), along(h, at.1))
}

fn cut(path: &Path, at: (f32, f32), zoom: f32) -> Result<PathBuf> {
    let picture = image::open(path)?.to_rgb8();
    let (x, y, side) = square(picture.dimensions(), at, zoom);
    let part: RgbImage = imageops::crop_imm(&picture, x, y, side, side).to_image();
    let part = if side > SIDE { imageops::thumbnail(&part, SIDE, SIDE) } else { part };
    attach::store(&part, &attach::outgoing())
}

/// Telegram's limits for a moving profile picture, with a little to spare
const FILM: Duration = Duration::from_millis(9_800);
const HEAVIEST: u64 = 2_000_000;

/// Writes the chosen square of a film anew.
fn cut_film(from: &Path, at: (f32, f32), zoom: f32) -> Result<PathBuf> {
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_millis();
    std::fs::create_dir_all(attach::outgoing())?;
    let to = attach::outgoing().join(format!("face-{time}.mp4"));
    // A restless film may need a second try to become small enough.
    for bitrate in [1_300_000, 700_000, 350_000] {
        write_film(from, &to, at, zoom, bitrate)?;
        if std::fs::metadata(&to)?.len() <= HEAVIEST {
            return Ok(to);
        }
    }
    anyhow::bail!("the video is too large")
}

fn write_film(from: &Path, to: &Path, at: (f32, f32), zoom: f32, bitrate: u32) -> Result<()> {
    let mut film = video::Film::open(from)?;
    let mut writer = FilmWriter::create(to, (SIDE, SIDE), bitrate, false)?;
    let step = Duration::from_micros(1_000_000 / 30);
    // Others hear nothing, but the writer wants something for the sound.
    let silence = vec![0; FilmWriter::RATE as usize / 10];
    let (mut next, mut any) = (Duration::ZERO, false);
    while let Some((time, frame)) = film.next_frame()? {
        if time >= FILM {
            break;
        }
        if any && time + step / 2 < next {
            continue;
        }
        let (x, y, side) = square(frame.dimensions(), at, zoom);
        let part = imageops::crop_imm(&frame, x, y, side, side).to_image();
        let part = match side {
            SIDE => part,
            SIDE.. => imageops::thumbnail(&part, SIDE, SIDE),
            _ => imageops::resize(&part, SIDE, SIDE, imageops::FilterType::Triangle),
        };
        writer.picture(&part, time)?;
        (next, any) = (time + step, true);
        while writer.heard() < next {
            writer.sound(&silence)?;
        }
    }
    ensure!(any, "the video has no pictures");
    writer.finish()?;
    video::index_first(to)
}

/// The first picture of a film, to choose the part from.
fn prepare_film(path: &Path) -> Result<(PathBuf, (u32, u32))> {
    let (_, frame) = video::Film::open(path)?.next_frame()?.context("the video has no pictures")?;
    let size = frame.dimensions();
    ensure!(size.0.min(size.1) >= SMALLEST, "too small");
    Ok((attach::store(&frame, &attach::outgoing())?, size))
}

/// Turns the picture upright and keeps a copy that is not larger than needed.
fn prepare(path: &Path) -> Result<(PathBuf, (u32, u32))> {
    let picture = attach::upright(std::fs::read(path)?, |w, h| {
        let scale = (SIDE as f32 * 3. / w.min(h).max(1) as f32).min(1.);
        ((w as f32 * scale).ceil() as u32, (h as f32 * scale).ceil() as u32)
    })?;
    let size = picture.dimensions();
    ensure!(size.0.min(size.1) >= SMALLEST, "too small");
    Ok((attach::store(&picture, &attach::outgoing())?, size))
}

/// Where the code can be found.
pub fn describe(kind: &AuthenticationCodeType) -> String {
    use AuthenticationCodeType as Kind;
    match kind {
        Kind::TelegramMessage(_) => t("own_the_code_has_come").into(),
        Kind::Sms(_) => t("own_the_code_will_come").into(),
        Kind::SmsWord(_) => t("own_a_word_will_come").into(),
        Kind::SmsPhrase(_) => t("own_a_phrase_will_come").into(),
        Kind::Call(_) => t("own_you_will_get_a").into(),
        Kind::MissedCall(call) => say("own_you_will_get_a_call", &[("phone_number_prefix", &call.phone_number_prefix), ("length", &call.length)]),
        Kind::Fragment(at) => say("own_you_can_get_the", &[("url", &at.url)]),
        _ => t("own_enter_the_code_sent").into(),
    }
}

/// What went wrong, in words.
pub fn explain(message: &str) -> String {
    let waiting = |seconds: &str| {
        let seconds: i64 = seconds.trim().parse().unwrap_or(0);
        match seconds {
            0..60 => t("own_try_again_in_a").to_string(),
            60..3600 => say("own_try_again_in_min", &[("value", &((seconds + 59) / 60))]),
            _ => say("own_try_again_in_h", &[("value", &((seconds + 3599) / 3600))]),
        }
    };
    if let Some(seconds) = message.strip_prefix("Too Many Requests: retry after ") {
        return say("own_too_many_attempts", &[("value", &waiting(seconds))]);
    }
    for fresh in ["PASSWORD_TOO_FRESH_", "SESSION_TOO_FRESH_"] {
        if let Some(seconds) = message.strip_prefix(fresh) {
            return say("own_telegram_does_not_allow", &[("value", &waiting(seconds))]);
        }
    }
    match message {
        "PHONE_NUMBER_INVALID" => t("own_there_is_no_such_number"),
        "PHONE_NUMBER_OCCUPIED" => t("own_this_number_already_has"),
        "PHONE_NUMBER_BANNED" => t("own_this_number_is_banned"),
        "PHONE_CODE_INVALID" | "PHONE_CODE_EMPTY" | "CODE_INVALID" => t("lng_bad_code"),
        "PHONE_CODE_EXPIRED" | "EMAIL_HASH_EXPIRED" => t("own_the_code_is_outdated"),
        "FRESH_CHANGE_PHONE_FORBIDDEN" => {
            t("own_you_signed_in_here")
        }
        "PASSWORD_HASH_INVALID" => t("own_the_current_password_is"),
        "PASSWORD_MISSING" => {
            t("own_turn_the_cloud_password")
        }
        "EMAIL_INVALID" | "EMAIL_NOT_ALLOWED" => t("own_this_email_will_not"),
        "PASSWORD_RECOVERY_EXPIRED" => t("own_the_code_is_outdated"),
        "PASSWORD_RECOVERY_NA" => t("own_no_email_is_linked"),
        "PHOTO_CROP_SIZE_SMALL" => t("own_the_photo_is_too"),
        message => return say("own_it_did_not_work", &[("message", &message)]),
    }
    .into()
}

/// Digits with a plus, or nothing if it cannot be a phone number.
pub fn phone_number(text: &str) -> Option<String> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let odd = text.chars().any(|ch| !ch.is_ascii_digit() && !" +-()".contains(ch));
    (!odd && (7..=15).contains(&digits.len())).then(|| format!("+{digits}"))
}

/// The code was right.
fn confirmed(phone: &str, keep: bool) -> Outcome {
    match keep {
        true => Outcome::Told(say("lng_confirm_phone_success", &[("phone", &phone)])),
        false => Outcome::Done(t("own_the_phone_number_is")),
    }
}

/// Asks for a code to the number whose account somebody wants to delete:
/// ConfirmPhone::resolve. A link that is old or false gives no step.
pub async fn keep_account(link: types::InternalLinkTypePhoneNumberConfirmation, client: i32) -> Result<Option<Step>, types::Error> {
    let settings = Some(types::PhoneNumberAuthenticationSettings::default());
    let kind = PhoneNumberCodeType::ConfirmOwnership(types::PhoneNumberCodeTypeConfirmOwnership { hash: link.hash });
    let phone = link.phone_number;
    match functions::send_phone_number_code(phone.clone(), settings, kind, client).await {
        Ok(enums::AuthenticationCodeInfo::AuthenticationCodeInfo(info)) => {
            Ok(Some(Step::PhoneCode { phone: shown(&phone), how: describe(&info.r#type), keep: true }))
        }
        Err(error) if error.code == 400 => Ok(None),
        Err(error) => Err(error),
    }
}

/// A number of a link, which has no sign in front
fn shown(phone: &str) -> String {
    format!("+{}", phone.trim_start_matches('+'))
}

/// Problems that can be seen without asking Telegram.
fn problem(step: &Step, texts: &[String]) -> Option<&'static str> {
    let text = |i: usize| texts.get(i).map_or("", |text| text.trim());
    match step {
        Step::Phone if phone_number(text(0)).is_none() => {
            Some(t("own_enter_the_whole_number_with"))
        }
        Step::PhoneCode { .. } | Step::EmailCode { .. } | Step::Recover { .. }
            if text(0).is_empty() =>
        {
            Some(t("lng_change_phone_code_title"))
        }
        Step::Code { old: true } | Step::DropCode if texts[0].is_empty() => {
            Some(t("own_enter_the_current_code"))
        }
        Step::Code { old } if texts[*old as usize].is_empty() => Some(t("own_enter_a_new_code")),
        Step::Code { old } if texts[*old as usize] != texts[*old as usize + 1] => {
            Some(t("own_the_codes_do_not"))
        }
        Step::Renew { .. } if texts[0].is_empty() => Some(t("lng_cloud_password_enter_new")),
        Step::Renew { .. } if texts[0] != texts[1] => Some(t("lng_cloud_password_differ")),
        Step::Renew { .. } if text(2) == texts[0] => Some(t("own_the_hint_must_not")),
        Step::Place { .. } if crate::messages::places::read(text(0)).is_none() => {
            Some(t("own_no_coordinates_are_found"))
        }
        Step::DropPassword | Step::Press { .. } | Step::Give { .. } if texts[0].is_empty() => {
            Some(t("lng_cloud_password_enter_old"))
        }
        Step::Note { .. } if text(0).chars().count() > 128 => Some(t("own_no_more_than_128")),
        Step::Tag { .. } if text(0).chars().count() > crate::chats::tags::LONGEST => {
            Some(t("own_no_more_than_12"))
        }
        Step::Password { old } => {
            let new = *old as usize;
            if *old && texts[0].is_empty() {
                Some(t("lng_cloud_password_enter_old"))
            } else if texts[new].is_empty() {
                Some(t("lng_cloud_password_enter_new"))
            } else if texts[new] != texts[new + 1] {
                Some(t("lng_cloud_password_differ"))
            } else if text(new + 2) == texts[new] {
                Some(t("own_the_hint_must_not"))
            } else if !text(new + 3).is_empty() && !text(new + 3).contains('@') {
                Some(t("own_check_the_email_address"))
            } else {
                None
            }
        }
        Step::Forget { shipping: false, payment: false, .. } => Some(t("own_forget_nothing")),
        Step::Email if texts[0].is_empty() => Some(t("lng_cloud_password_enter_old")),
        Step::Email if !text(1).contains('@') => Some(t("own_check_the_email_address")),
        _ => None,
    }
}

async fn send(step: Step, texts: Vec<String>, me: i64, client: i32) -> Result<Outcome, types::Error> {
    let text = |i: usize| texts.get(i).map_or("", |text| text.trim()).to_string();
    let password = |state: enums::PasswordState| {
        let enums::PasswordState::PasswordState(state) = state;
        Outcome::Password(state)
    };
    Ok(match step {
        // The picture has been cut out before.
        Step::Picture { path, film, chat, suggest, public, .. } => {
            let moving = film.is_some();
            let photo = InputFile::Local(types::InputFileLocal {
                path: film.unwrap_or(path).to_string_lossy().into_owned(),
            });
            let photo = if moving {
                InputChatPhoto::Animation(types::InputChatPhotoAnimation {
                    animation: photo,
                    main_frame_timestamp: 0.,
                })
            } else {
                InputChatPhoto::Static(types::InputChatPhotoStatic { photo })
            };
            if chat > 0 {
                if suggest {
                    functions::suggest_user_profile_photo(chat, photo, client).await?;
                    return Ok(Outcome::Done(t("own_the_photo_is_suggested")));
                }
                // A bot of the user gets it for everybody.
                let enums::User::User(user) = functions::get_user(chat, client).await?;
                if matches!(user.r#type, enums::UserType::Bot(bot) if bot.can_be_edited) {
                    functions::set_bot_profile_photo(chat, Some(photo), client).await?;
                    return Ok(Outcome::Done(t("own_the_photo_is_changed")));
                }
                functions::set_user_personal_profile_photo(chat, Some(photo), client).await?;
                return Ok(Outcome::Done(t("own_you_see_this_photo")));
            }
            if chat != 0 {
                functions::set_chat_photo(chat, Some(photo), client).await?;
                return Ok(Outcome::Done(t("own_the_photo_is_changed")));
            }
            functions::set_profile_photo(photo, public, client).await?;
            Outcome::Done(if public { t("own_public_photo_set") } else { t("own_the_profile_photo_is") })
        }
        Step::DropPublic => {
            let UserFullInfo::UserFullInfo(info) = functions::get_user_full_info(me, client).await?;
            if let Some(photo) = info.public_photo {
                functions::delete_profile_photo(photo.id, client).await?;
            }
            Outcome::Done(t("own_public_photo_gone"))
        }
        Step::Forget { shipping, payment, sure: false } => {
            Outcome::Next(Step::Forget { shipping, payment, sure: true })
        }
        Step::Forget { shipping, payment, .. } => {
            if shipping {
                functions::delete_saved_order_info(client).await?;
            }
            if payment {
                functions::delete_saved_credentials(client).await?;
            }
            Outcome::Done(t("own_forget_done"))
        }
        Step::DropPicture => {
            let UserFullInfo::UserFullInfo(info) = functions::get_user_full_info(me, client).await?;
            if let Some(photo) = info.photo {
                functions::delete_profile_photo(photo.id, client).await?;
            }
            Outcome::Done(t("own_the_profile_photo_is_deleted"))
        }
        Step::Phone => {
            let phone = phone_number(&texts[0]).unwrap_or_default();
            let settings = Some(types::PhoneNumberAuthenticationSettings::default());
            let kind = PhoneNumberCodeType::Change;
            let enums::AuthenticationCodeInfo::AuthenticationCodeInfo(info) =
                functions::send_phone_number_code(phone.clone(), settings, kind, client).await?;
            Outcome::Next(Step::PhoneCode { phone, how: describe(&info.r#type), keep: false })
        }
        Step::PhoneCode { phone, keep, .. } => {
            functions::check_phone_number_code(text(0), client).await?;
            confirmed(&phone, keep)
        }
        Step::Password { old } => {
            let new = old as usize;
            let current = if old { texts[0].clone() } else { String::new() };
            let email = text(new + 3);
            let (secret, hint) = (texts[new].clone(), text(new + 2));
            let with_email = !email.is_empty();
            password(functions::set_password(current, secret, hint, with_email, email, client).await?)
        }
        Step::DropPassword => {
            let (current, none) = (texts[0].clone(), String::new);
            password(functions::set_password(current, none(), none(), false, none(), client).await?)
        }
        Step::Email => {
            let current = texts[0].clone();
            password(functions::set_recovery_email_address(current, text(1), client).await?)
        }
        Step::EmailCode { .. } => {
            password(functions::check_recovery_email_address_code(text(0), client).await?)
        }
        Step::Recover { login, .. } => {
            let code = text(0);
            if login {
                functions::check_authentication_password_recovery_code(code.clone(), client).await?;
            } else {
                functions::check_password_recovery_code(code.clone(), client).await?;
            }
            Outcome::Next(Step::Renew { login, code })
        }
        Step::Renew { login, code } => {
            let (secret, hint) = (texts[0].clone(), text(2));
            if login {
                // Telegram lets the user in at once.
                functions::recover_authentication_password(code, secret, hint, client).await?;
                return Ok(Outcome::Done(t("own_the_new_password_is")));
            }
            password(functions::recover_password(code, secret, hint, client).await?)
        }
        Step::Press { chat, message, data } => {
            let payload = enums::CallbackQueryPayload::DataWithPassword(
                types::CallbackQueryPayloadDataWithPassword { password: texts[0].clone(), data },
            );
            let enums::CallbackQueryAnswer::CallbackQueryAnswer(answer) =
                functions::get_callback_query_answer(chat, message, payload, client).await?;
            Outcome::Bot(answer)
        }
        Step::Tag { kind } => {
            let tag = crate::telegram::requests::reaction_type(kind);
            functions::set_saved_messages_tag_label(tag, text(0), client).await?;
            Outcome::Done(t("own_the_tag_is_renamed"))
        }
        Step::Give { chat, user } => {
            crate::people::looks::give(chat, user, texts[0].clone(), client).await?;
            Outcome::Done(t("own_the_ownership_is_transferred"))
        }
        Step::Room { room } => {
            functions::set_video_chat_title(room, text(0), client).await?;
            Outcome::Done(t("own_the_name_is_changed"))
        }
        Step::Note { user } => {
            let note = types::FormattedText { text: text(0), entities: Vec::new() };
            functions::set_user_note(user, note, client).await?;
            Outcome::Done(t("own_the_note_is_saved"))
        }
        // It is sent by the window itself.
        Step::Place { .. } | Step::Code { .. } | Step::DropCode => Outcome::Done(""),
        Step::Timer { .. }
        | Step::Period { .. }
        | Step::Birthday { .. }
        | Step::Away { .. }
        | Step::About
        | Step::Support
        | Step::Scope { .. }
        | Step::ClearAlerts { .. } => {
            Outcome::Done("")
        }
        Step::Session { .. } | Step::Device | Step::Site { .. } | Step::LeaveSite { .. } => Outcome::Done(""),
    })
}

/// Answers for the made-up account. The password there is `demo`, the code `12345`.
fn pretend(
    step: Step,
    texts: &[String],
    mut state: types::PasswordState,
) -> Result<Outcome, types::Error> {
    let refuse = |message: &str| Err(types::Error { code: 400, message: message.into() });
    let code = |email: &str| {
        let pattern = email.trim().chars().take(1).collect::<String>() + "***@example.com";
        Some(types::EmailAddressAuthenticationCodeInfo { email_address_pattern: pattern, length: 5 })
    };
    Ok(match step {
        Step::Picture { public: true, .. } => Outcome::Done(t("own_public_photo_set")),
        Step::Picture { .. } => Outcome::Done(t("own_the_profile_photo_is")),
        Step::DropPublic => Outcome::Done(t("own_public_photo_gone")),
        Step::Forget { shipping, payment, sure: false } => {
            Outcome::Next(Step::Forget { shipping, payment, sure: true })
        }
        Step::Forget { .. } => Outcome::Done(t("own_forget_done")),
        Step::DropPicture => Outcome::Done(t("own_the_profile_photo_is_deleted")),
        Step::Phone => Outcome::Next(Step::PhoneCode {
            phone: phone_number(&texts[0]).unwrap_or_default(),
            how: describe(&AuthenticationCodeType::TelegramMessage(Default::default())),
            keep: false,
        }),
        Step::PhoneCode { .. } if texts[0].trim() != "12345" => return refuse("PHONE_CODE_INVALID"),
        Step::PhoneCode { phone, keep, .. } => confirmed(&phone, keep),
        Step::EmailCode { .. } | Step::Recover { .. } if texts[0].trim() != "12345" => {
            return refuse("CODE_INVALID");
        }
        Step::Recover { login, .. } => {
            Outcome::Next(Step::Renew { login, code: texts[0].trim().into() })
        }
        Step::Note { .. } => Outcome::Done(t("own_the_note_is_saved")),
        Step::Tag { .. } => Outcome::Done(t("own_the_tag_is_renamed")),
        Step::Room { .. } => Outcome::Done(t("own_the_name_is_changed")),
        Step::Give { .. } if texts[0] == "demo" => Outcome::Done(t("own_the_ownership_is_transferred")),
        Step::Press { .. } | Step::Give { .. } if texts[0] != "demo" => return refuse("PASSWORD_HASH_INVALID"),
        Step::Press { .. } | Step::Give { .. } => Outcome::Done(t("own_the_bot_has_got")),
        Step::Renew { login: true, .. }
        | Step::Place { .. }
        | Step::Code { .. }
        | Step::Timer { .. }
        | Step::Period { .. }
        | Step::Birthday { .. }
        | Step::Away { .. }
        | Step::About
        | Step::Support
        | Step::Scope { .. }
        | Step::ClearAlerts { .. }
        | Step::Session { .. }
        | Step::Device
        | Step::Site { .. }
        | Step::LeaveSite { .. }
        | Step::DropCode => {
            Outcome::Done(t("own_the_new_password_is"))
        }
        Step::Renew { .. } => {
            state.password_hint = texts[2].clone();
            Outcome::Password(state)
        }
        Step::EmailCode { .. } => {
            state.recovery_email_address_code_info = None;
            (state.has_password, state.has_recovery_email_address) = (true, true);
            Outcome::Password(state)
        }
        Step::DropPassword | Step::Email | Step::Password { old: true } if texts[0] != "demo" => {
            return refuse("PASSWORD_HASH_INVALID");
        }
        Step::DropPassword => Outcome::Password(Default::default()),
        Step::Email => {
            state.recovery_email_address_code_info = code(&texts[1]);
            Outcome::Password(state)
        }
        Step::Password { old } => {
            let email = &texts[old as usize + 3];
            state.password_hint = texts[old as usize + 2].clone();
            state.has_password = old || email.is_empty();
            state.recovery_email_address_code_info = code(email).filter(|_| !email.is_empty());
            Outcome::Password(state)
        }
    })
}

/// The title, and the main button with its colour.
pub fn form_words(form: &Form) -> (&'static str, &'static str, &'static str) {
    let (title, action, color) = match &form.step {
        Step::Picture { suggest: true, .. } => (t("own_suggest_a_photo"), t("lng_about_random_send"), "lightButtonFg"),
        Step::Picture { .. } => (t("lng_mediaview_profile_photo"), t("own_set"), "lightButtonFg"),
        Step::DropPicture => (t("own_deleting_a_photo"), t("lng_box_delete"), "attentionButtonFg"),
        Step::Phone => (t("own_changing_the_number"), t("own_get_the_code"), "lightButtonFg"),
        Step::PhoneCode { keep: true, .. } => (t("lng_confirm_phone_title"), t("lng_confirm_phone_send"), "lightButtonFg"),
        Step::PhoneCode { .. } => (t("own_code_for_the_new"), t("own_change_the_number"), "lightButtonFg"),
        Step::Password { old: false } => (t("own_new_cloud_password"), t("own_turn_on"), "lightButtonFg"),
        Step::Password { old: true } => (t("own_changing_the_password"), t("lng_ai_compose_tone_save"), "lightButtonFg"),
        Step::DropPassword => (t("lng_cloud_password_remove"), t("lng_manage_messages_ttl_disable"), "attentionButtonFg"),
        Step::Email => (t("own_recovery_email"), t("own_get_the_code"), "lightButtonFg"),
        Step::EmailCode { .. } => (t("lng_signin_code"), t("lng_bot_emoji_status_confirm"), "lightButtonFg"),
        Step::Recover { .. } => (t("lng_settings_cloud_password_email_recovery_subtitle"), t("lng_community_admin_continue"), "lightButtonFg"),
        Step::Renew { .. } => (t("own_new_cloud_password"), t("lng_ai_compose_tone_save"), "lightButtonFg"),
        Step::Place { .. } => (t("own_send_a_location"), t("lng_about_random_send"), "lightButtonFg"),
        Step::Code { old: false } => (t("own_new_passcode"), t("own_turn_on"), "lightButtonFg"),
        Step::Code { old: true } => (t("own_changing_the_passcode"), t("lng_ai_compose_tone_save"), "lightButtonFg"),
        Step::Press { .. } => (t("own_confirmation_by_password"), t("lng_bot_emoji_status_confirm"), "lightButtonFg"),
        Step::Tag { .. } => (t("own_tag_name"), t("lng_ai_compose_tone_save"), "lightButtonFg"),
        Step::Give { .. } => (t("own_new_owner"), t("lng_gift_transfer_button"), "attentionButtonFg"),
        Step::Room { .. } => (t("own_call_title"), t("lng_ai_compose_tone_save"), "lightButtonFg"),
        Step::Note { .. } => (t("lng_contact_add_notes"), t("lng_ai_compose_tone_save"), "lightButtonFg"),
        Step::DropCode => (t("own_turn_the_passcode_off"), t("own_turn_off"), "attentionButtonFg"),
        Step::DropPublic => (t("lng_edit_privacy_profile_photo_public_remove"), t("lng_box_delete"), "attentionButtonFg"),
        Step::Timer { .. } => (t("lng_settings_ttl_title"), t("lng_sure_enable"), "lightButtonFg"),
        Step::Away { .. } => (t("lng_passcode_autolock"), t("lng_settings_save"), "lightButtonFg"),
        Step::About => ("Rustgram", "", "lightButtonFg"),
        Step::Support => (t("lng_settings_ask_question"), t("lng_settings_ask_ok"), "lightButtonFg"),
        Step::Period { .. } => (t("lng_manage_messages_ttl_title"), t("lng_settings_save"), "lightButtonFg"),
        Step::Birthday { .. } => (t("lng_settings_birthday_title"), t("lng_settings_save"), "lightButtonFg"),
        Step::Scope { .. } => (t("lng_notification_exceptions_title"), t("lng_box_ok"), "lightButtonFg"),
        Step::ClearAlerts { .. } => {
            let button = t("lng_notification_exceptions_clear_button");
            (t("lng_notification_exceptions_clear"), button, "attentionButtonFg")
        }
        Step::Session { own: true, .. } => (t("lng_sessions_info"), "", "lightButtonFg"),
        Step::Session { .. } => (t("lng_sessions_info"), t("lng_sessions_terminate"), "attentionButtonFg"),
        Step::Device => (t("lng_settings_rename_device_title"), t("lng_settings_save"), "lightButtonFg"),
        Step::Site { .. } => (t("lng_sessions_info"), t("lng_settings_disconnect"), "attentionButtonFg"),
        Step::LeaveSite { .. } => {
            (t("lng_settings_disconnect_title"), t("lng_settings_disconnect"), "attentionButtonFg")
        }
        Step::Forget { .. } => {
            (t("lng_clear_payment_info_title"), t("lng_clear_payment_info_clear"), "attentionButtonFg")
        }
    };
    (title, if form.busy { t("own_intro_wait") } else { action }, color)
}

/// Sends a code to the e-mail; the answer says where it went.
async fn ask_recovery(login: bool, client: i32) -> Result<String, types::Error> {
    if login {
        functions::request_authentication_password_recovery(client).await?;
        return Ok(String::new());
    }
    let enums::EmailAddressAuthenticationCodeInfo::EmailAddressAuthenticationCodeInfo(info) =
        functions::request_password_recovery(client).await?;
    Ok(info.email_address_pattern)
}

impl Rustgram {
    // The boxes

    /// The password is forgotten. `known` is how Telegram hints at the e-mail.
    pub fn forgot_password(
        &mut self,
        login: bool,
        known: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let pattern = "a***@example.com".into();
            self.ask_form(Step::Recover { login, pattern }, window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = ask_recovery(login, client).await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(pattern) => {
                    let pattern = match (pattern.is_empty(), known.is_empty()) {
                        (false, _) => pattern,
                        (true, false) => known,
                        (true, true) => t("own_the_email_linked_to").into(),
                    };
                    this.ask_form(Step::Recover { login, pattern }, window, cx)
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(explain(&error.message), cx)
                }
            });
        })
        .detach();
    }

    pub fn ask_form(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let mut fields = Vec::new();
        let mut field = |hint: &'static str, secret: bool| {
            let field = cx.new(|cx| {
                let field = TextInput::new(hint, cx);
                if secret { field.masked() } else { field }
            });
            cx.subscribe_in(&field, window, |this, field, event, window, cx| match event {
                InputEvent::Submitted => {
                    // Enter goes from field to field, and sends from the last one.
                    let next = this.form().and_then(|form| {
                        let at = form.fields.iter().position(|other| other == field)?;
                        form.fields.get(at + 1).cloned()
                    });
                    match next {
                        Some(next) => window.focus(&next.focus_handle(cx), cx),
                        None => this.submit_form(window, cx),
                    }
                }
                InputEvent::Changed => {
                    let place = this.form().is_some_and(|form| {
                        form.error = None;
                        matches!(form.step, Step::Place { .. })
                    });
                    if place && let Some(at) = crate::messages::places::read(field.read(cx).text()) {
                        this.want_map_at(at, cx);
                    }
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            fields.push(field);
        };
        match &step {
            Step::Picture { .. } | Step::DropPicture | Step::DropPublic => {}
            Step::Timer { .. } | Step::Period { .. } | Step::Birthday { .. } | Step::Forget { .. } => {}
            Step::Scope { .. } | Step::ClearAlerts { .. } => {}
            Step::Away { .. } | Step::About | Step::Support => {}
            Step::Session { .. } | Step::Site { .. } | Step::LeaveSite { .. } => {}
            Step::Device => field(t("lng_settings_device_name"), false),
            Step::Phone => field(t("own_new_number_for_example"), false),
            Step::PhoneCode { .. } | Step::EmailCode { .. } | Step::Recover { .. } => {
                field(t("lng_code_ph"), false)
            }
            Step::Renew { .. } => {
                field(t("own_new_password"), true);
                field(t("own_new_password_again"), true);
                field(t("own_a_hint_if_you"), false);
            }
            Step::Place { .. } => field(t("own_coordinates_or_a_link"), false),
            Step::Code { old } => {
                if *old {
                    field(t("own_current_code"), true);
                }
                field(t("own_new_code"), true);
                field(t("own_new_code_again"), true);
            }
            Step::Press { .. } | Step::Give { .. } => field(t("lng_settings_cloud_password_start_title"), true),
            Step::Room { .. } => field(t("own_for_example_a_meeting"), false),
            Step::Tag { .. } => field(t("own_for_example_recipes"), false),
            Step::Note { .. } => field(t("own_for_example_where_you"), false),
            Step::DropCode => field(t("own_current_code"), true),
            Step::Password { old } => {
                if *old {
                    field(t("own_current_password"), true);
                }
                field(t("own_new_password"), true);
                field(t("own_new_password_again"), true);
                field(t("own_a_hint_if_you"), false);
                field(t("own_recovery_email"), false);
            }
            Step::DropPassword => field(t("own_current_password"), true),
            Step::Email => {
                field(t("own_current_password"), true);
                field(t("own_new_email"), false);
            }
        }
        if let Step::Note { user } = &step {
            let old = self.notes.get(user).cloned().unwrap_or_default();
            fields[0].update(cx, |field, cx| field.set(&old, cx));
        }
        if matches!(step, Step::Device) {
            super::window::keep_short(&fields[0], super::window::DEVICE_NAME, cx);
            let name = self.layout.device.clone().unwrap_or_default();
            fields[0].update(cx, |field, cx| field.set(&name, cx));
        }
        if let Step::Room { room } = &step {
            let old = self.rooms.get(room).map(|info| info.title.clone()).unwrap_or_default();
            fields[0].update(cx, |field, cx| field.set(&old, cx));
        }
        if let Step::Tag { kind } = &step {
            let old = self.tag_label(kind);
            fields[0].update(cx, |field, cx| field.set(&old, cx));
        }
        self.forms += 1;
        let form = Form { step, fields, error: None, busy: false, number: self.forms };
        self.ask(Dialog::Form(form), window, cx);
    }

    /// Opens the note about a contact after asking what is written there now.
    pub fn ask_note(&mut self, user: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            return self.ask_form(Step::Note { user }, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_user_full_info(user, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(UserFullInfo::UserFullInfo(info)) => {
                    let note = info.note.map(|note| note.text).unwrap_or_default();
                    this.notes.insert(user, note);
                    this.ask_form(Step::Note { user }, window, cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(t("own_could_not_open_the_note").into(), cx);
                }
            });
        })
        .detach();
    }

    /// The open profile shows the new text at once.
    fn note_changed(&mut self, user: i64, note: String) {
        let here = self.profile.as_ref().map(|profile| profile.peer);
        let same = here.is_some_and(|peer| self.chat(peer).map_or(peer, |chat| chat.peer) == user);
        if let Some(profile) = self.profile.as_mut().filter(|_| same) {
            profile.lines.retain(|(_, label)| *label != t(NOTE));
            if !note.is_empty() {
                profile.lines.push((note.clone(), t(NOTE)));
            }
        }
        self.notes.insert(user, note);
    }

    /// What the open form is about, for the parts of it that change
    pub fn form_step(&mut self) -> Option<&mut Step> {
        self.form().filter(|form| !form.busy).map(|form| &mut form.step)
    }

    fn form(&mut self) -> Option<&mut Form> {
        match &mut self.dialog {
            Some(Dialog::Form(form)) => Some(form),
            _ => None,
        }
    }

    /// The main button of the box, or Enter in its last field.
    pub fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form().filter(|form| !form.busy).cloned() else { return };
        let texts: Vec<String> =
            form.fields.iter().map(|field| field.read(cx).text().to_string()).collect();
        if let Some(problem) = problem(&form.step, &texts) {
            self.form_failed(form.number, problem.into(), cx);
            return;
        }
        if matches!(form.step, Step::Code { .. } | Step::DropCode) {
            match self.change_code(&form.step, &texts, cx) {
                Ok(text) => {
                    self.close_dialog(window, cx);
                    self.notify_user(text.into(), cx);
                }
                Err(error) => self.form_failed(form.number, error, cx),
            }
            return;
        }
        // These say what they have to say by themselves.
        match &form.step {
            Step::Timer { seconds } => {
                self.close_dialog(window, cx);
                return self.start_timer(*seconds, cx);
            }
            Step::Period { wheel } => {
                self.close_dialog(window, cx);
                return self.ask_timer(PERIODS[wheel.index()], window, cx);
            }
            Step::Away { wheels: [hours, minutes] } => {
                let after = (hours.index() * 60 + minutes.index()) as u32;
                // TimeInput::showError: no time at all is not saved.
                if after == 0 {
                    return;
                }
                self.close_dialog(window, cx);
                return self.change_layout(|layout| layout.lock_after = Some(after), cx);
            }
            Step::About => return self.close_dialog(window, cx),
            Step::Support => {
                self.close_dialog(window, cx);
                return self.ask_support(window, cx);
            }
            Step::Birthday { wheels } => {
                self.close_dialog(window, cx);
                return self.set_birthday(Some(Self::birthday_chosen(wheels)), cx);
            }
            Step::Scope { kind, .. } => {
                self.close_dialog(window, cx);
                return self.toggle_scope(*kind, cx);
            }
            Step::ClearAlerts { kind } => {
                self.close_dialog(window, cx);
                return self.clear_alerts(*kind, cx);
            }
            Step::Session { id, own } => {
                self.close_dialog(window, cx);
                if !own {
                    self.ask(Dialog::EndSession { id: Some(*id) }, window, cx);
                }
                return;
            }
            Step::Device => {
                self.close_dialog(window, cx);
                return self.rename_device(&texts[0], cx);
            }
            Step::Site { id } => {
                self.close_dialog(window, cx);
                return self.ask_leave_site(*id, window, cx);
            }
            Step::LeaveSite { id, bot, block, .. } => {
                self.close_dialog(window, cx);
                self.leave_site(*id, cx);
                if *block {
                    self.block_sender(*bot, true, cx);
                }
                return;
            }
            _ => {}
        }
        // Other steps may have no fields at all.
        if let Step::Place { chat } = &form.step
            && let Some(at) = crate::messages::places::read(&texts[0])
        {
            self.close_dialog(window, cx);
            self.send_place(*chat, at, cx);
            return;
        }
        if let Some(form) = self.form() {
            (form.busy, form.error) = (true, None);
        }
        cx.notify();
        let (number, me) = (form.number, self.me);
        let client = self.td.as_ref().map(|td| td.client);
        let known = self.settings.as_ref().and_then(|settings| settings.password.clone());
        cx.spawn_in(window, async move |this, cx| {
            let mut step = form.step;
            let note = texts.first().map(|text| text.trim().to_string());
            if let Step::Picture { path, film, at, zoom, .. } = &mut step {
                let (from, moving, place, zoom) = (path.clone(), film.clone(), *at, *zoom);
                let work = cx.background_executor().spawn(async move {
                    let moving = moving.map(|film| cut_film(&film, place, zoom)).transpose()?;
                    anyhow::Ok((cut(&from, place, zoom)?, moving))
                });
                match work.await {
                    // A new account gets it once there is one.
                    Ok((ready, None)) if this.update(cx, |this, cx| this.entry_keeps(ready.clone(), cx)).unwrap_or(false) => {
                        let _ = this.update_in(cx, |this, window, cx| this.close_dialog(window, cx));
                        return;
                    }
                    Ok(ready) => (*path, *film) = ready,
                    Err(error) => {
                        eprintln!("profile picture: {error:#}");
                        let _ = this.update(cx, |this, cx| {
                            this.form_failed(number, t("own_could_not_crop_the").into(), cx)
                        });
                        return;
                    }
                }
            }
            let result = match client {
                Some(client) => send(step.clone(), texts, me, client).await,
                None => pretend(step.clone(), &texts, known.unwrap_or_default()),
            };
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(outcome) => {
                    match (&step, note) {
                        (Step::Note { user }, Some(note)) => this.note_changed(*user, note),
                        (Step::Room { room }, Some(title)) => {
                            if let Some(info) = this.rooms.get_mut(room) {
                                info.title = title;
                            }
                        }
                        (Step::Tag { kind }, Some(label)) => this.tag_named(kind, label),
                        (Step::Picture { public: true, .. } | Step::DropPublic, _) => this.load_guests(cx),
                        _ => {}
                    }
                    if client.is_none() {
                        this.pretend_changed(&step);
                    }
                    this.form_done(number, outcome, window, cx)
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.form_failed(number, explain(&error.message), cx)
                }
            });
        })
        .detach();
    }

    fn pretend_changed(&mut self, step: &Step) {
        const PICTURE: i32 = -77;
        let me = self.me;
        if let Step::Picture { public: true, path, .. } = step {
            std::rc::Rc::make_mut(&mut self.files).insert(PICTURE - 1, path.clone());
        }
        if matches!(step, Step::Picture { public: true, .. } | Step::DropPublic) {
            let there = !matches!(step, Step::DropPublic);
            if let Some(settings) = &mut self.settings {
                settings.public_photo = Some(there.then_some((1, PICTURE - 1)));
            }
            return;
        }
        if let Step::Picture { path, chat, .. } = step
            && let Some(chat) = self.chat_mut(*chat)
        {
            chat.photo = Some(path.clone());
            return;
        }
        let Some(person) = self.people.get_mut(&me) else { return };
        match step {
            Step::Picture { path, .. } => {
                person.photo = PICTURE;
                std::rc::Rc::make_mut(&mut self.files).insert(PICTURE, path.clone());
            }
            Step::DropPicture => person.photo = 0,
            Step::PhoneCode { phone, keep: false, .. } => person.phone = phone.trim_start_matches('+').into(),
            _ => {}
        }
    }

    /// Shows an error in the box, or below if the box has been closed.
    fn form_failed(&mut self, number: u64, text: String, cx: &mut Context<Self>) {
        match self.form().filter(|form| form.number == number) {
            Some(form) => (form.busy, form.error) = (false, Some(text)),
            None => self.notify_user(text, cx),
        }
        cx.notify();
    }

    fn form_done(
        &mut self,
        number: u64,
        outcome: Outcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.form().is_some_and(|form| form.number == number);
        match outcome {
            Outcome::Done(text) => {
                if open {
                    self.close_dialog(window, cx);
                }
                self.notify_user(text.into(), cx);
            }
            Outcome::Told(words) => {
                if open {
                    self.close_dialog(window, cx);
                }
                self.ask(Dialog::Notice(words), window, cx);
            }
            Outcome::Next(step) if open => self.ask_form(step, window, cx),
            Outcome::Next(_) => {}
            Outcome::Bot(answer) => {
                if open {
                    self.close_dialog(window, cx);
                }
                self.bot_said(answer, cx);
            }
            Outcome::Password(state) => {
                let waiting = state.recovery_email_address_code_info.clone();
                self.change_settings(|settings| settings.password = Some(state), cx);
                match waiting {
                    Some(info) if open => {
                        let pattern = info.email_address_pattern;
                        self.ask_form(Step::EmailCode { pattern }, window, cx);
                    }
                    Some(_) => {}
                    None => {
                        if open {
                            self.close_dialog(window, cx);
                        }
                        self.notify_user(t("own_saved").into(), cx);
                    }
                }
            }
        }
    }

    /// tg://login?code: the code of a message, for the box that waits for it.
    pub fn code_came(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        let waits = self.form().filter(|form| matches!(form.step, Step::PhoneCode { .. }));
        let Some(field) = waits.and_then(|form| form.fields.first().cloned()) else { return };
        field.update(cx, |field, cx| field.set(code, cx));
        self.submit_form(window, cx);
    }

    /// Asks for another code.
    fn send_again(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.form().filter(|form| !form.busy) else { return };
        let (number, phone) = (form.number, matches!(form.step, Step::PhoneCode { .. }));
        let forgotten = match form.step {
            Step::Recover { login, .. } => Some(login),
            _ => None,
        };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user(t("own_the_code_in_the").into(), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = if phone {
                functions::resend_phone_number_code(None, client).await.map(|info| {
                    let enums::AuthenticationCodeInfo::AuthenticationCodeInfo(info) = info;
                    Some(describe(&info.r#type))
                })
            } else if let Some(login) = forgotten {
                ask_recovery(login, client).await.map(|_| None)
            } else {
                functions::resend_recovery_email_address_code(client).await.map(|_| None)
            };
            let _ = this.update(cx, |this, cx| match result {
                Ok(new) => {
                    let form = this.form().filter(|form| form.number == number);
                    if let (Some(Form { step: Step::PhoneCode { how, .. }, .. }), Some(new)) =
                        (form, new)
                    {
                        *how = new;
                    }
                    this.notify_user(t("own_the_code_is_sent").into(), cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    // TDLib says so in many words when it is too early.
                    let text = match error.message.as_str() {
                        message if message.contains("can't be resent") => {
                            t("own_the_code_cant_be").into()
                        }
                        message => explain(message),
                    };
                    this.form_failed(number, text, cx)
                }
            });
        })
        .detach();
    }

    pub fn form_box(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let quiet = |text: String| div().text_color(c("windowSubTextFg")).child(text);
        let words = match &form.step {
            Step::Picture { film: Some(_), .. } => {
                t("own_choose_a_part_the")
                    .into()
            }
            Step::Picture { size, .. } => match (most(*size) > 1., size.0 == size.1) {
                (true, _) => t("own_zoom_the_photo_with"),
                (_, false) => t("own_drag_the_photo_to"),
                _ => "",
            }
            .into(),
            Step::DropPicture => {
                t("own_delete_the_current_profile").into()
            }
            Step::Phone => t("own_the_account_chats_and")
                .into(),
            Step::PhoneCode { phone, how, keep: true } => {
                format!("{}\n\n{how}", say("lng_confirm_phone_about", &[("phone", &phone)]))
            }
            Step::PhoneCode { phone, how, .. } => say("own_the_new_number", &[("phone", &phone), ("how", &how)]),
            Step::Password { old: false } => {
                t("own_the_password_will_be")
                    .into()
            }
            Step::Password { old: true } => t("own_if_you_leave_the").into(),
            Step::DropPassword => t("own_one_code_from_telegram").into(),
            Step::Email => t("own_a_code_will_come").into(),
            Step::EmailCode { pattern } => say("own_we_have_sent_the_code", &[("pattern", &pattern)]),
            Step::Recover { pattern, .. } => say("own_we_have_sent_the_code_to", &[("pattern", &pattern)]),
            Step::Renew { .. } => t("own_the_old_password_will").into(),
            Step::Place { .. } => t("own_paste_coordinates_or_a")
                .into(),
            Step::Code { .. } => t("own_digits_and_letters_are")
                .into(),
            Step::DropCode | Step::Period { .. } | Step::Birthday { .. } => String::new(),
            Step::Away { .. } | Step::About => String::new(),
            Step::Support => t("lng_settings_ask_sure").into(),
            Step::Session { .. } | Step::Device | Step::Site { .. } => String::new(),
            Step::LeaveSite { domain, .. } => tf("lng_settings_disconnect_sure", &[("domain", domain)]),
            Step::DropPublic => t("lng_edit_privacy_profile_photo_public_about").into(),
            Step::Timer { seconds } => tf("lng_settings_ttl_after_sure", &[("after_duration", &after(*seconds))]),
            Step::Scope { kind, count } => {
                let key = match kind {
                    ChatKind::Private => "lng_notification_about_private_chats",
                    ChatKind::Group => "lng_notification_about_groups",
                    ChatKind::Channel => "lng_notification_about_channels",
                };
                tn(key, *count, &[]).replace("**", "")
            }
            Step::ClearAlerts { .. } => t("lng_notification_exceptions_clear_sure").into(),
            Step::Forget { sure: false, .. } => t("lng_clear_payment_info_sure").into(),
            Step::Forget { .. } => t("lng_clear_payment_info_confirm").into(),
            Step::Press { chat, .. } => say("own_asks_you_to_confirm", &[("value", &self.chat_name(*chat))]),
            Step::Tag { .. } => t("own_the_name_beside_the").into(),
            Step::Room { .. } => t("own_all_participants_will_see_it").into(),
            Step::Give { chat, user } => say("own_will_become_the_owner", &[("value", &self.chat_name(*user)), ("value2", &self.chat_name(*chat))]),
            Step::Note { user } => {
                say("own_only_you_see_the", &[("value", &self.chat_name(*user))])
            }
        };
        let picture = match &form.step {
            Step::Picture { path, size, at, zoom, .. } => {
                Some(self.picture_part(path, *size, *at, *zoom, cx))
            }
            _ => None,
        };
        let period = match &form.step {
            Step::Period { wheel } => {
                Some(wheels(vec![self.wheel(0, 1., wheel, |i| period(PERIODS[i]), cx)]))
            }
            Step::Birthday { wheels } => Some(self.birthday_box(wheels, cx)),
            Step::Away { wheels: [hours, minutes] } => Some(wheels(vec![
                self.wheel(0, 0.5, hours, |i| tn("lng_hours_tiny", i as i64, &[]), cx),
                self.wheel(1, 0.5, minutes, |i| tn("lng_minutes_tiny", i as i64, &[]), cx),
            ])),
            _ => None,
        };
        let view = match form.step {
            Step::Scope { kind, .. } => {
                let open = cx.listener(move |this, _, window, cx| {
                    this.close_dialog(window, cx);
                    this.turn_to(Page::Kind(kind as u8), window, cx)
                });
                Some(row_link(t("lng_notification_exceptions_view"), open).mt(px(16.)))
            }
            Step::Support => {
                let faq = cx.listener(|this, _, window, cx| {
                    this.close_dialog(window, cx);
                    this.open_faq(window, cx)
                });
                Some(row_link(t("lng_settings_faq_button"), faq).mt(px(16.)))
            }
            _ => None,
        };
        let card = match form.step {
            Step::Session { id, .. } => self.session_card(id, cx),
            Step::Site { id } => self.site_card(id),
            _ => None,
        };
        let about = matches!(form.step, Step::About).then(|| self.about_card(cx));
        type Flip = fn(&mut Step) -> Option<&mut bool>;
        let marks: Vec<(&'static str, String, bool, Flip)> = match &form.step {
            Step::Forget { shipping, payment, sure: false } => vec![
                ("forget-shipping", t("lng_clear_payment_info_shipping").into(), *shipping, |step| match step {
                    Step::Forget { shipping, .. } => Some(shipping),
                    _ => None,
                }),
                ("forget-payment", t("lng_clear_payment_info_payment").into(), *payment, |step| match step {
                    Step::Forget { payment, .. } => Some(payment),
                    _ => None,
                }),
            ],
            Step::LeaveSite { bot, block, .. } if *bot != 0 => {
                let label = tf("lng_settings_disconnect_block", &[("name", &self.chat_name(*bot))]);
                vec![("leave-block", label, *block, |step| match step {
                    Step::LeaveSite { block, .. } => Some(block),
                    _ => None,
                })]
            }
            _ => Vec::new(),
        };
        let marks = marks.into_iter().map(|(id, label, on, part)| {
            let row = div().id(id).mt(px(16.)).flex().items_center().gap(px(12.)).cursor_pointer();
            crate::ui::key_stop(row, "windowBgOver").child(Mark(on)).child(label).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(mark) = this.form_step().and_then(part) {
                        *mark = !on;
                    }
                    if let Some(form) = this.form() {
                        form.error = None;
                    }
                    cx.notify();
                },
            ))
        });
        let map = matches!(form.step, Step::Place { .. })
            .then(|| crate::messages::places::read(form.fields[0].read(cx).text()))
            .flatten()
            .map(|at| self.map_preview(at));
        let coded = matches!(
            form.step,
            Step::PhoneCode { .. } | Step::EmailCode { .. } | Step::Recover { .. }
        );
        div()
            .children(picture)
            .when(!words.is_empty(), |el| el.child(quiet(words)))
            .children(period)
            .children(view)
            .children(marks)
            .children(card)
            .children(about)
            .children(form.fields.iter().map(|input| field(input).wrong(form.error.is_some())))
            .children(map)
            .when(coded, |el| {
                el.child(
                    div()
                        .id("send-again")
                        .mt(px(12.))
                        .cursor_pointer()
                        .text_color(c("windowActiveTextFg"))
                        .child(t("own_intro_code_again"))
                        .on_click(cx.listener(|this, _, _, cx| this.send_again(cx))),
                )
            })
            .children(form.error.clone().map(|error| {
                div().mt(px(12.)).text_color(c("attentionButtonFg")).child(error)
            }))
    }

    fn zoom_picture(&mut self, to: impl Fn(f32) -> f32, cx: &mut Context<Self>) {
        if let Some(Form { step: Step::Picture { size, at, zoom, .. }, busy: false, .. }) =
            self.form()
        {
            let new = to(*zoom).clamp(1., most(*size));
            *at = zoomed(*size, *at, *zoom, new);
            *zoom = new;
            cx.notify();
        }
    }

    /// The square that will be kept, with the whole picture moving behind it.
    fn picture_part(
        &self,
        path: &Path,
        (w, h): (u32, u32),
        at: (f32, f32),
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = SHOWN / w.min(h).max(1) as f32 * zoom;
        let (width, height) = (w as f32 * scale, h as f32 * scale);
        let extra = (width - SHOWN, height - SHOWN);
        let most = most((w, h));
        let picture = div()
            .id("picture-part")
            .relative()
            .size(px(SHOWN))
            .overflow_hidden()
            .rounded(px(6.))
            .when(extra.0 > 0.5 || extra.1 > 0.5, |el| el.cursor_grab())
            .child(
                img(path.to_path_buf())
                    .absolute()
                    .w(px(width))
                    .h(px(height))
                    .left(px(-extra.0 * at.0))
                    .top(px(-extra.1 * at.1)),
            )
            // Others see it round.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .border_2()
                    .border_color(gpui::white().opacity(0.7)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    if let Some(Form { step: Step::Picture { at, grabbed, .. }, busy: false, .. }) =
                        this.form()
                    {
                        *grabbed =
                            Some(((event.position.x.as_f32(), event.position.y.as_f32()), *at));
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if let Some(Form { step: Step::Picture { at, grabbed, .. }, .. }) = this.form() {
                    if !event.dragging() {
                        *grabbed = None;
                    }
                    if let Some((from, before)) = *grabbed {
                        let along = |now: f32, from: f32, before: f32, extra: f32| match extra > 0.5 {
                            true => (before - (now - from) / extra).clamp(0., 1.),
                            false => before,
                        };
                        *at = (
                            along(event.position.x.as_f32(), from.0, before.0, extra.0),
                            along(event.position.y.as_f32(), from.1, before.1, extra.1),
                        );
                        cx.notify();
                    }
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let turned = event.delta.pixel_delta(px(20.)).y.as_f32();
                this.zoom_picture(|zoom| zoom * (turned / 400.).exp(), cx);
            }));
        let line = (most > 1.).then(|| {
            // Where the line is on the screen, for the mouse
            let left = Rc::new(Cell::new(0.));
            let place = left.clone();
            let done = (zoom - 1.) / (most - 1.);
            let to = move |x: gpui::Pixels| {
                1. + ((x.as_f32() - left.get()) / SHOWN).clamp(0., 1.) * (most - 1.)
            };
            let pull = to.clone();
            div()
                .id("picture-zoom")
                .relative()
                .mt(px(8.))
                .w(px(SHOWN))
                .h(px(24.))
                .cursor_pointer()
                .child(
                    canvas(move |bounds, _, _| place.set(bounds.origin.x.as_f32()), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(11.))
                        .w_full()
                        .h(px(3.))
                        .rounded_full()
                        .bg(c("windowSubTextFg").opacity(0.3)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(11.))
                        .w(px(SHOWN * done))
                        .h(px(3.))
                        .rounded_full()
                        .bg(c("windowBgActive")),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .left(px((SHOWN - 15.) * done))
                        .size(px(15.))
                        .rounded_full()
                        .bg(c("windowBgActive")),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let zoom = to(event.position.x);
                        this.zoom_picture(|_| zoom, cx);
                    }),
                )
                .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                    if event.dragging() {
                        let zoom = pull(event.position.x);
                        this.zoom_picture(|_| zoom, cx);
                    }
                }))
        });
        div().flex().flex_col().items_center().pb(px(10.)).child(picture).children(line)
    }

    pub fn pick_picture(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("lng_story_choose_media").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| this.use_picture(path, chat, window, cx));
            }
        })
        .detach();
    }

    pub fn use_picture(
        &mut self,
        path: PathBuf,
        chat: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let film = Some(path.clone()).filter(|path| video::is_video(path));
        let moving = film.is_some();
        let work = cx.background_executor().spawn(async move {
            if moving { prepare_film(&path) } else { prepare(&path) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let ready = work.await;
            let _ = this.update_in(cx, |this, window, cx| match ready {
                Ok((path, size)) => {
                    let suggest = std::mem::take(&mut this.suggesting) && chat > 0;
                    let next = this.settings.as_mut().filter(|_| chat == 0);
                    let public = next.is_some_and(|settings| std::mem::take(&mut settings.public_next));
                    this.ask_form(Step::Picture { chat, suggest, public, path, film, size, at: (0.5, 0.5), zoom: 1., grabbed: None }, window, cx)
                }
                Err(error) => {
                    eprintln!("profile picture: {error:#}");
                    let text = t("own_a_jpg_png_or_webp");
                    this.notify_user(text.into(), cx);
                }
            });
        })
        .detach();
    }

    // The password

    pub fn password_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(state) = &settings.password else {
            return vec![note(t("own_loading")).pt(px(14.)).into_any_element()];
        };
        let mut body = vec![
            note(
                t("own_the_cloud_password_is"),
            )
            .pt(px(14.))
            .into_any_element(),
        ];
        let link = |id: &'static str, label: &'static str, value: &str, step: Step| {
            row(id, label, value.into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ask_form(step.clone(), window, cx)
                }))
                .into_any_element()
        };
        let waiting = state.recovery_email_address_code_info.as_ref();
        if let Some(info) = waiting {
            let pattern = info.email_address_pattern.clone();
            body.push(head(t("own_the_email_waits_for")).into_any_element());
            body.push(link("email-code", t("own_enter_the_code_from"), &pattern.clone(), Step::EmailCode {
                pattern,
            }));
        }
        if state.has_password {
            let email = if state.has_recovery_email_address { t("own_yes") } else { t("lng_box_no") };
            body.push(link("password-change", t("lng_settings_cloud_password_manage_password_change"), "", Step::Password { old: true }));
            body.push(link("password-email", t("own_recovery_email"), email, Step::Email));
            if state.has_recovery_email_address {
                body.push(
                    row("password-forgot", t("lng_signin_recover"), "".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.forgot_password(false, String::new(), window, cx)
                        }))
                        .into_any_element(),
                );
            }
        } else if waiting.is_none() {
            body.push(link("password-new", t("own_turn_the_password_on"), "", Step::Password { old: false }));
        }
        if waiting.is_some() {
            body.push(
                danger("email-cancel", t("own_do_not_confirm_this"))
                    .on_click(cx.listener(|this, _, _, cx| this.forget_email(cx)))
                    .into_any_element(),
            );
        }
        body.extend(self.reset_rows(state, cx));
        if state.has_password {
            body.push(gap().into_any_element());
            body.push(
                danger("password-drop", t("own_turn_the_password_off"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask_form(Step::DropPassword, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        body
    }

    fn forget_email(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.change_settings(
                |settings| {
                    if let Some(state) = &mut settings.password {
                        state.recovery_email_address_code_info = None;
                    }
                },
                cx,
            );
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = functions::cancel_recovery_email_address_verification(client).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(enums::PasswordState::PasswordState(state)) => {
                    this.change_settings(|settings| settings.password = Some(state), cx)
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(explain(&error.message), cx)
                }
            });
        })
        .detach();
    }

    // Exceptions

    pub fn ask_except(
        &mut self,
        private: Private,
        allow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rules = self.settings.as_ref().and_then(|settings| settings.rules.get(&private));
        let Some(chosen) = rules.map(|access| access.exceptions(allow).clone()) else { return };
        self.choose_people(Purpose::Rule(private, allow), chosen, window, cx);
    }

    /// Opens the box where people and groups are chosen.
    pub fn choose_people(
        &mut self,
        purpose: Purpose,
        chosen: Exceptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let find = cx.new(|cx| TextInput::new(t("lng_country_ph"), cx));
        cx.subscribe(&find, |_, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        self.ask(Dialog::Except(Except { purpose, first: chosen.clone(), chosen, find }), window, cx);
    }

    /// Who sees the stories for close friends
    pub fn ask_friends(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let people = self.friends.clone();
            return self.show_friends(people, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_close_friends(client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(enums::Users::Users(found)) => this.show_friends(found.user_ids, window, cx),
                Err(error) => {
                    this.notify_user(say("own_the_list_did_not", &[("message", &error.message)]), cx)
                }
            });
        })
        .detach();
    }

    fn show_friends(&mut self, people: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_people(Purpose::Friends, Exceptions { people, ..Default::default() }, window, cx);
    }

    fn save_friends(&mut self, people: Vec<i64>, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.friends = people;
            return;
        };
        self.attempt(t("own_the_list_was_not"), cx, async move {
            functions::set_close_friends(people, client).await
        });
    }

    pub fn save_except(&mut self, except: Except, window: &mut Window, cx: &mut Context<Self>) {
        let Except { purpose, chosen, first, .. } = except;
        if chosen == first {
            return;
        }
        match purpose {
            Purpose::Friends => self.save_friends(chosen.people, cx),
            Purpose::Block => chosen.people.into_iter().for_each(|id| self.block_sender(id, true, cx)),
            Purpose::Timer => self.time_chats([chosen.people, chosen.groups].concat(), cx),
            Purpose::Alerts(kind) => self.add_alerts(kind, [chosen.people, chosen.groups].concat(), cx),
            Purpose::Auto(of, always) => {
                self.force_downloads(of, always, [chosen.people, chosen.groups].concat(), cx)
            }
            Purpose::Rule(private, allow) => {
                let rules = self.settings.as_ref().and_then(|settings| settings.rules.get(&private));
                if let Some(access) = rules {
                    let new = access.with_exceptions(allow, chosen);
                    self.store_rules(private, new, window, cx);
                }
            }
        }
    }

    pub fn except_box(&self, except: &Except, scale: f32, cx: &mut Context<Self>) -> Div {
        let query = except.find.read(cx).text().trim().to_lowercase();
        // The chosen ones first, then chats from the newest, then other contacts
        let (first, now) = (&except.first, &except.chosen);
        let mut ids: Vec<(i64, bool)> = first.people.iter().chain(&first.groups).map(|id| (*id, *id < 0)).collect();
        let mut chats: Vec<&model::Chat> = self
            .chats
            .iter()
            .filter(|chat| match (except.purpose, chat.kind) {
                (Purpose::Alerts(kind), other) => kind == other,
                (Purpose::Auto(of, _), other) => of == crate::media::options::source(other),
                (Purpose::Block, other) => other == ChatKind::Private,
                (_, ChatKind::Private) => self.people.get(&chat.peer).is_none_or(|p| !p.bot),
                (_, ChatKind::Group) => true,
                (_, ChatKind::Channel) => false,
            })
            .collect();
        let place = |chat: &model::Chat| {
            chat.lists.get(&model::ALL).or(chat.lists.get(&model::ARCHIVE)).map(|place| place.0)
        };
        chats.retain(|chat| place(chat).is_some());
        chats.sort_by_key(|chat| std::cmp::Reverse(place(chat)));
        ids.extend(chats.iter().map(|chat| match chat.kind {
            ChatKind::Private => (chat.peer, false),
            _ => (chat.id, true),
        }));
        let mut contacts: Vec<_> = self.people.iter().filter(|(_, person)| person.contact).collect();
        contacts.sort_by(|a, b| a.1.name.cmp(&b.1.name));
        // The others are about chats that are there.
        if matches!(except.purpose, Purpose::Rule(..) | Purpose::Friends | Purpose::Block) {
            ids.extend(contacts.iter().map(|(id, _)| (**id, false)));
        }
        let mut seen = std::collections::HashSet::new();
        ids.retain(|(id, _)| seen.insert(*id) && *id != self.me);
        if except.purpose == Purpose::Friends {
            // Only contacts can be close friends.
            ids.retain(|(id, group)| {
                let contact = self.people.get(id).is_some_and(|person| person.contact);
                !group && (contact || first.people.contains(id))
            });
        }
        if let (Purpose::Block, Some(settings)) = (except.purpose, &self.settings) {
            ids.retain(|(id, _)| !settings.blocked.ids.contains(id));
        }
        let rows: Vec<_> = ids
            .into_iter()
            .map(|(id, group)| (id, group, self.chat_name(id)))
            .filter(|(_, _, name)| name.to_lowercase().contains(&query))
            .map(|(id, group, name)| {
                let name = match (name.is_empty(), group) {
                    (false, _) => name,
                    (true, true) => t("lng_sr_chat_group").into(),
                    (true, false) => t("own_a_user").into(),
                };
                let photo = self.face_of(id);
                let on = now.people.contains(&id) || now.groups.contains(&id);
                let about = match except.purpose {
                    Purpose::Timer => match self.chat(id).map_or(0, |chat| chat.timer) {
                        0 => Some(t("lng_settings_ttl_select_chats_status_disabled").to_string()),
                        time => {
                            Some(tf("lng_settings_ttl_select_chats_status", &[("after_duration", &after(time))]))
                        }
                    },
                    Purpose::Alerts(_) => {
                        let muted = self.chat(id).is_some_and(|chat| chat.muted);
                        Some(t(if muted { "lng_notification_exceptions_muted" } else { "lng_notification_exceptions_unmuted" }).into())
                    }
                    _ => group.then(|| t("own_all_participants").into()),
                };
                person_row(("except", id as u64))
                    .child(avatar(id, &name, photo, 32.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(emoji::text(&name)))
                            .children(about.map(|about| {
                                div().text_color(c("windowSubTextFg")).text_size(px(12.)).child(about)
                            })),
                    )
                    .when(on, |el| el.child(icon("history_sent", c("windowActiveTextFg"), scale)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Dialog::Except(except)) = &mut this.dialog {
                            let chosen = &mut except.chosen;
                            let list = if group { &mut chosen.groups } else { &mut chosen.people };
                            match list.iter().position(|other| *other == id) {
                                Some(at) => drop(list.remove(at)),
                                None => list.push(id),
                            }
                        }
                        cx.notify();
                    }))
            })
            .collect();
        // Kinds of users stand above the list: PrivacyExceptionsBoxController
        let mut kinds = Vec::new();
        if let Purpose::Rule(private, allow) = except.purpose
            && query.is_empty()
        {
            let mut kind = |id: &'static str, sign, label, about, on: bool, change: fn(&mut Exceptions)| {
                kinds.push(
                    person_row((id, 0))
                        .child(
                            div()
                                .flex_none()
                                .size(px(32.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(c("windowBgActive"))
                                .child(icon(sign, c("windowFgActive"), scale)),
                        )
                        .child(div().flex_1().min_w_0().child(t(label)).child(
                            div().truncate().text_color(c("windowSubTextFg")).text_size(px(12.)).child(t(about)),
                        ))
                        .when(on, |el| el.child(icon("history_sent", c("windowActiveTextFg"), scale)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Dialog::Except(except)) = &mut this.dialog {
                                change(&mut except.chosen);
                            }
                            cx.notify();
                        })),
                )
            };
            if private.by_premium(allow) {
                let (label, about) = ("lng_edit_privacy_premium", "lng_edit_privacy_premium_status");
                kind("except-premium", "menu_star", label, about, now.premium, |chosen| chosen.premium = !chosen.premium);
            }
            if private.by_bots() {
                let (label, about) = ("lng_edit_privacy_miniapps", "lng_edit_privacy_miniapps_status");
                kind("except-bots", "folders_folders_bots", label, about, now.bots, |chosen| chosen.bots = !chosen.bots);
            }
        }
        let title = |key| {
            div().px(px(24.)).pt(px(8.)).pb(px(4.)).text_color(c("windowSubTextFg")).text_size(px(12.)).child(t(key))
        };
        div()
            .child(div().mx(px(-24.)).child(search(&except.find)))
            .child(div().mx(px(-24.)).child(crate::kit::scroll::scrolled(
                "except-scroll",
                div()
                    .id("except-list")
                    .h(px(300.))
                    .overflow_y_scroll()
                    .when(!kinds.is_empty(), |el| {
                        el.child(title("lng_edit_privacy_user_types"))
                            .children(kinds)
                            .child(title("lng_edit_privacy_users_and_groups"))
                    })
                    .children(rows),
                |bar| bar.solid().edges(),
            )))
    }

    /// The rows below the choice of a privacy setting: only those that change
    /// something for it.
    pub fn except_rows(&self, access: &Access, private: Private, cx: &mut Context<Self>) -> Vec<AnyElement> {
        [(true, "always_empty"), (false, "never_empty")]
            .into_iter()
            .filter(|(allow, _)| access.offers(*allow))
            .map(|(allow, label)| {
                let id = if allow { "except-allow" } else { "except-refuse" };
                row(id, private.words(label), access.exceptions(allow).words(|id| self.crowd(id)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let who = if allow { Who::Nobody } else { Who::All };
                        if !this.rule_locked(private, who, cx) {
                            this.ask_except(private, allow, window, cx)
                        }
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// The face at the top of the account page, with what can be done to it:
    /// SetupPhoto of settings_information.cpp.
    pub fn picture_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        // uploadUserpicButton and its border, at an edge of the photo
        let button = |id: &'static str, sign: &'static str, tip: &'static str| {
            let button = div()
                .id(id)
                .absolute()
                .bottom(px(-2.))
                .size(px(36.))
                .rounded_full()
                .border_2()
                .border_color(c("boxBg"))
                .bg(c("activeButtonBg"))
                .hover(|s| s.bg(c("activeButtonBgOver")))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(Glyph(sign, "activeButtonFg", 1.));
            crate::kit::tooltip::tip(button, tip)
        };
        let line = |top: f32| div().absolute().left(px(22.)).right(px(22.)).top(px(top)).truncate().text_center();
        let phone = if me.phone.is_empty() { String::new() } else { format!("+{}", me.phone) };
        vec![
            div()
                .relative()
                .flex_none()
                .h(px(162.)) // settingsInfoPhotoHeight
                .flex()
                .justify_center()
                .pt(px(2.))
                .child(
                    avatar(self.me, &me.name, self.files.get(&me.photo), 100.)
                        .relative()
                        .child(
                            button("picture-new", "settings_photo", t("own_choose_a_photo"))
                                .right(px(-8.))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.change_settings(|settings| settings.public_next = false, cx);
                                    this.pick_picture(0, window, cx)
                                })),
                        )
                        // Telegram Desktop has this in the menu of the viewer.
                        .when(me.photo != 0, |el| {
                            el.child(button("picture-drop", "menu_delete", t("own_delete_the_photo")).left(px(-8.)).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.ask_form(Step::DropPicture, window, cx)
                                }),
                            ))
                        }),
                )
                .child(
                    line(109.)
                        .text_size(px(17.))
                        .line_height(px(23.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(emoji::text(&me.name)),
                )
                .child(
                    line(131.)
                        .text_color(c(if me.online { "windowActiveTextFg" } else { "windowSubTextFg" }))
                        .child(me.status.clone()),
                )
                .into_any_element(),
            gap().into_any_element(),
            row("account-phone", t("lng_contact_phone"), phone)
                .on_click(cx.listener(|this, _, window, cx| this.ask_form(Step::Phone, window, cx)))
                .into_any_element(),
            gap().into_any_element(),
        ]
    }
}

/// A box that is marked or not, where the scale of the screen is not at hand
#[derive(IntoElement)]
struct Mark(bool);

impl RenderOnce for Mark {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        crate::kit::toggles::check(self.0, window.scale_factor())
    }
}

impl Except {
    pub fn title(&self) -> &'static str {
        match self.purpose {
            Purpose::Friends => t("lng_story_privacy_close_friends"),
            Purpose::Timer => t("lng_settings_ttl_title"),
            Purpose::Block => t("lng_blocked_list_add"),
            Purpose::Alerts(_) => t("lng_notification_exceptions_add"),
            Purpose::Auto(_, true) => t("lng_media_auto_always_title"),
            Purpose::Auto(_, false) => t("lng_media_auto_never_title"),
            Purpose::Rule(Private::Unpaid, _) => Private::Unpaid.label(),
            Purpose::Rule(_, true) => t("lng_edit_privacy_calls_always_title"),
            Purpose::Rule(_, false) => t("lng_edit_privacy_calls_never_title"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_becomes_a_small_square() {
        let dir = std::env::temp_dir().join(format!("rustgram-face-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let from = dir.join("wide.mp4");
        video::write_sample(&from, 640, 360, 12);
        let to = dir.join("square.mp4");
        write_film(&from, &to, (0.5, 0.5), 1., 1_300_000).unwrap();
        let info = video::probe(&to).unwrap();
        assert_eq!((info.width, info.height), (SIDE, SIDE));
        assert!((8..=10).contains(&info.seconds), "{}", info.seconds);
        assert!(std::fs::metadata(&to).unwrap().len() <= HEAVIEST);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_forgotten_password_is_replaced() {
        let step = Step::Recover { login: false, pattern: String::new() };
        assert!(problem(&step, &[" ".into()]).is_some());
        assert!(pretend(step.clone(), &["1".into()], Default::default()).is_err());
        let next = pretend(step, &["12345".into()], Default::default());
        let Ok(Outcome::Next(step @ Step::Renew { login: false, .. })) = next else { panic!() };
        let texts = |a: &str, b: &str, c: &str| [a.to_string(), b.to_string(), c.to_string()];
        assert_eq!(problem(&step, &texts("a", "b", "")), Some("Пароли не совпадают"));
        assert!(problem(&step, &texts("a", "a", "a")).is_some());
        assert!(problem(&step, &texts("a", "a", "")).is_none());
    }

    #[test]
    fn the_square_stays_inside() {
        assert_eq!(square((400, 200), (0., 0.), 1.), (0, 0, 200));
        assert_eq!(square((400, 200), (0.5, 0.5), 1.), (100, 0, 200));
        assert_eq!(square((400, 200), (7., 7.), 1.), (200, 0, 200));
        assert_eq!(square((200, 301), (1., 1.), 1.), (0, 101, 200));
        assert_eq!(square((300, 300), (0.5, 0.5), 1.), (0, 0, 300));
    }

    #[test]
    fn zooming_keeps_the_middle() {
        let size = (1200, 800);
        assert_eq!(square(size, (0.5, 0.5), 2.), (400, 200, 400));
        // Never smaller than Telegram takes
        assert_eq!(square(size, (0., 0.), 100.).2, SMALLEST);
        assert_eq!(most((200, 160)), 1.);
        let middle = |at, zoom| {
            let (x, y, side) = square(size, at, zoom);
            (x + side / 2, y + side / 2)
        };
        let at = zoomed(size, (0.25, 0.5), 1., 2.);
        assert_eq!(middle((0.25, 0.5), 1.), middle(at, 2.));
        // At the edge the part cannot grow beyond the picture.
        let back = zoomed(size, (0., 0.), 4., 1.);
        assert_eq!(square(size, back, 1.), (0, 0, 800));
    }

    #[test]
    fn a_picture_is_cut_to_a_square() {
        let photo = crate::telegram::td::root().join("assets/demo/photo.jpg");
        let (path, size) = prepare(&photo).unwrap();
        assert!(size.0 != size.1);
        let made = image::open(cut(&path, (1., 1.), 1.).unwrap()).unwrap();
        assert_eq!(made.width(), made.height());
        assert!((SMALLEST..=SIDE).contains(&made.width()));
    }

    #[test]
    fn mistakes_are_seen_before_sending() {
        let texts = |texts: &[&str]| texts.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(phone_number("+7 (999) 660-00-00").as_deref(), Some("+79996600000"));
        assert_eq!(phone_number("12"), None);
        assert_eq!(phone_number("+7999660000a"), None);
        let new = Step::Password { old: false };
        assert_eq!(problem(&new, &texts(&["a b", "a b", "", ""])), None);
        assert!(problem(&new, &texts(&["one", "two", "", ""])).is_some());
        assert!(problem(&new, &texts(&["one", "one", "one", ""])).is_some());
        assert!(problem(&new, &texts(&["one", "one", "", "nowhere"])).is_some());
        let change = Step::Password { old: true };
        assert!(problem(&change, &texts(&["", "one", "one", "", ""])).is_some());
        assert_eq!(problem(&change, &texts(&["old", "one", "one", "", "a@b.c"])), None);
    }

    #[test]
    fn waiting_is_told_in_words() {
        assert_eq!(
            explain("Too Many Requests: retry after 120"),
            "Слишком много попыток. Попробуйте через 2 мин."
        );
        assert!(explain("SESSION_TOO_FRESH_86400").ends_with("24 ч."));
    }
}
