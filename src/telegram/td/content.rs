//! Turns what TDLib sends into the types of `model`.

use crate::kit::lang::{say, t};
use crate::{
    media::attach::Attachment,
    messages::{about::who, rich::Entity},
    telegram::model::{
        ALL, ARCHIVE, Card, CardKind, Chat, Clip, Folder, Media, MediaKind, Message,
        ReactionKind, Reply, StickerItem, clock, day, folder_icon, list_date, now,
    },
    people::profile::{Person, Section},
    telegram::requests,
};
use base64::{Engine, prelude::BASE64_STANDARD};
use std::{collections::HashMap, sync::Arc};
use tdlib_rs::{
    enums::{
        DiceStickers, ChatList, SearchMessagesFilter, InputFile, InputMessageContent, MessageContent, MessageReplyTo, MessageSelfDestructType, MessageSender,
        StickerFormat, StickerFullType, ThumbnailFormat,
        UserStatus,
    }, types,
};

pub fn user_status(status: &UserStatus) -> (bool, String) {
    match status {
        UserStatus::Online(_) => (true, t("lng_status_online").into()),
        UserStatus::Offline(s) => {
            let at = s.was_online as i64;
            let when = if day(at) == day(now()) {
                say("own_at_2", &[("value", &clock(at))])
            } else {
                list_date(at)
            };
            (false, say("own_last_seen", &[("when", &when)]))
        }
        UserStatus::Recently(_) => (false, t("lng_status_recently").into()),
        UserStatus::LastWeek(_) => (false, t("lng_status_last_week").into()),
        UserStatus::LastMonth(_) => (false, t("lng_status_last_month").into()),
        UserStatus::Empty => (false, t("lng_status_offline").into()),
    }
}

pub fn still_thumbnail(sticker: &types::Sticker) -> Option<&types::File> {
    sticker.thumbnail.as_ref().and_then(still_file)
}

pub fn sticker_items(stickers: &[types::Sticker]) -> Vec<StickerItem> {
    let item = |sticker: &types::Sticker| {
        let animated = sticker.format != StickerFormat::Webp;
        let thumbnail = match still_thumbnail(sticker) {
            Some(file) => file.id,
            None if animated => 0,
            None => sticker.sticker.id,
        };
        StickerItem {
            file: sticker.sticker.id,
            thumbnail,
            animated,
            width: sticker.width as f32,
            height: sticker.height as f32,
            emoji: sticker.emoji.clone(),
            set: sticker.set_id,
            effect: match &sticker.full_type {
                StickerFullType::Regular(kind) => kind.premium_animation.as_ref().map_or(0, |file| file.id),
                _ => 0,
            },
            custom: match &sticker.full_type {
                StickerFullType::CustomEmoji(kind) => kind.custom_emoji_id,
                _ => 0,
            },
        }
    };
    stickers.iter().map(item).collect()
}

pub fn gif_media(film: &types::Animation) -> Media {
    let still = film.thumbnail.as_ref().and_then(still_file).map_or(0, |file| file.id);
    let (width, height) = match (film.width, film.height) {
        (w, h) if w > 0 && h > 0 => (w as f32, h as f32),
        _ => (320., 180.),
    };
    Media {
        kind: MediaKind::Gif,
        label: "GIF".into(),
        file: still,
        full: still,
        thumb: still,
        motion: Some(film.animation.id),
        clip: Some(Clip { file: film.animation.id, seconds: film.duration }),
        width,
        height,
        preview: blurred(&film.minithumbnail),
        veiled: false,
    }
}

pub fn blurred(mini: &Option<types::Minithumbnail>) -> Option<Arc<gpui::Image>> {
    let bytes = BASE64_STANDARD.decode(&mini.as_ref()?.data).ok()?;
    Some(Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes)))
}

/// The moving picture of a message that is a single emoji, or the effect of a
/// Premium sticker.
pub fn lively(content: &MessageContent) -> Option<(Media, &types::File)> {
    if let MessageContent::MessageSticker(m) = content
        && let StickerFullType::Regular(types::StickerFullTypeRegular { premium_animation: Some(effect) }) =
            &m.sticker.full_type
    {
        let media = sticker_items(std::slice::from_ref(&m.sticker)).remove(0).media();
        return Some((Media { file: effect.id, motion: Some(effect.id), ..media }, effect));
    }
    let sticker = match content {
        MessageContent::MessageAnimatedEmoji(m) => m.animated_emoji.sticker.as_ref()?,
        MessageContent::MessageGiveaway(m) => m.sticker.as_ref()?,
        _ => return None,
    };
    let media = sticker_items(std::slice::from_ref(sticker)).remove(0).media();
    Some((media, &sticker.sticker))
}

/// What TDLib needs to send a file
pub fn attachment_content(
    photo: Attachment,
    as_file: bool,
    caption: Option<types::FormattedText>,
    veil: bool,
) -> InputMessageContent {
    let local = |path: &std::path::Path| {
        let path = path.to_string_lossy().into_owned();
        InputFile::Local(types::InputFileLocal { path })
    };
    if let Some((duration, shape)) = &photo.spoken {
        return InputMessageContent::InputMessageVoiceNote(types::InputMessageVoiceNote {
            voice_note: local(&photo.original),
            duration: *duration,
            waveform: BASE64_STANDARD.encode(crate::media::voice::pack(shape)),
            caption,
            self_destruct_type: None,
        });
    }
    let thumbnail = photo.still.as_ref().map(|still| types::InputThumbnail {
        thumbnail: local(&still.path),
        width: still.width as i32,
        height: still.height as i32,
    });
    if as_file {
        return InputMessageContent::InputMessageDocument(types::InputMessageDocument {
            document: local(&photo.original),
            thumbnail,
            // Or Telegram would turn videos and pictures back into media.
            disable_content_type_detection: true,
            caption,
        });
    }
    if let Some(film) = photo.film.as_ref().filter(|_| photo.gif()) {
        return InputMessageContent::InputMessageAnimation(types::InputMessageAnimation {
            animation: local(&photo.path),
            thumbnail,
            added_sticker_file_ids: Vec::new(),
            duration: film.seconds as i32,
            width: photo.width as i32,
            height: photo.height as i32,
            caption,
            show_caption_above_media: false,
            has_spoiler: veil,
        });
    }
    if let Some(film) = &photo.film {
        return InputMessageContent::InputMessageVideo(types::InputMessageVideo {
            video: local(&photo.path),
            thumbnail,
            cover: photo.cover.as_ref().map(|cover| local(cover)),
            start_timestamp: 0,
            added_sticker_file_ids: Vec::new(),
            duration: film.seconds as i32,
            width: photo.width as i32,
            height: photo.height as i32,
            supports_streaming: film.streams,
            caption,
            show_caption_above_media: false,
            self_destruct_type: None,
            has_spoiler: veil,
        });
    }
    InputMessageContent::InputMessagePhoto(types::InputMessagePhoto {
        photo: local(&photo.path),
        thumbnail: None,
        added_sticker_file_ids: Vec::new(),
        width: photo.width as i32,
        height: photo.height as i32,
        caption,
        show_caption_above_media: false,
        self_destruct_type: None,
        has_spoiler: veil,
    })
}

/// Whether the picture may only be seen once, for a short time.
pub fn vanishes(content: &MessageContent) -> bool {
    match content {
        MessageContent::MessagePhoto(m) => m.is_secret,
        MessageContent::MessageVideo(m) => m.is_secret,
        MessageContent::MessageAnimation(m) => m.is_secret,
        MessageContent::MessageVideoNote(m) => m.is_secret,
        _ => false,
    }
}

/// Whether the message goes soon after it was opened, as TDLib decides what is
/// secret: of a voice message its contents do not tell it.
fn goes_soon(way: &Option<MessageSelfDestructType>) -> bool {
    way.as_ref().is_some_and(|way| match way {
        MessageSelfDestructType::Timer(timer) => timer.self_destruct_time <= 60,
        MessageSelfDestructType::Immediately => true,
    })
}

/// Whether the contents are something to see or to hear
fn sees_or_hears(content: &MessageContent) -> bool {
    use MessageContent::*;
    matches!(
        content,
        MessageAnimation(_) | MessageAudio(_) | MessagePhoto(_) | MessageVideo(_) | MessageVideoNote(_) | MessageVoiceNote(_)
    )
}

/// The picture of a message and the files to download for it at once.
pub fn content_media(content: &MessageContent) -> Option<(Media, Vec<&types::File>)> {
    let (mut media, files) = any_media(content)?;
    media.veiled = match content {
        MessageContent::MessagePhoto(m) => m.has_spoiler,
        MessageContent::MessageVideo(m) => m.has_spoiler,
        MessageContent::MessageAnimation(m) => m.has_spoiler,
        _ => false,
    };
    if vanishes(content) {
        // Only the blurred version is there until it is opened.
        (media.file, media.thumb) = (0, 0);
        if media.clip.is_some() {
            media.full = 0;
        }
        media.label = say("own_with_a_timer", &[("label", &media.label)]);
        return Some((media, Vec::new()));
    }
    Some((media, files))
}

/// The picture over the words about a gift
pub fn gift_media(sticker: Option<&types::Sticker>) -> Option<(Media, Vec<&types::File>)> {
    let sticker = sticker?;
    let mut media = sticker_items(std::slice::from_ref(sticker)).remove(0).media();
    media.label.clear();
    let still = media.motion.and_then(|_| still_thumbnail(sticker));
    Some((media, still.into_iter().chain([&sticker.sticker]).collect()))
}

pub fn video_media(video: &types::Video) -> (Media, Vec<&types::File>) {
    let still = video.thumbnail.as_ref().and_then(still_file);
    // Videos of unknown size still need a place to click.
    let (width, height) = match (video.width, video.height) {
        (w, h) if w > 0 && h > 0 => (w as f32, h as f32),
        _ => (320., 180.),
    };
    let media = Media {
        kind: MediaKind::Video,
        label: t("lng_group_call_video").into(),
        file: still.map_or(0, |file| file.id),
        full: still.map_or(0, |file| file.id),
        thumb: still.map_or(0, |file| file.id),
        motion: None,
        clip: Some(Clip { file: video.video.id, seconds: video.duration }),
        width,
        height,
        preview: blurred(&video.minithumbnail),
        veiled: false,
    };
    (media, still.into_iter().collect())
}

pub fn any_media(content: &MessageContent) -> Option<(Media, Vec<&types::File>)> {
    match content {
        MessageContent::MessagePhoto(m) => {
            let (media, file) = photo_media(&m.photo.sizes, &m.photo.minithumbnail)?;
            Some((media, vec![file]))
        }
        MessageContent::MessageSticker(m) => {
            let sticker = &m.sticker;
            let media = sticker_items(std::slice::from_ref(sticker)).remove(0).media();
            // Animated ones show their still picture until the first frame is ready.
            let still = media.motion.and_then(|_| still_thumbnail(sticker));
            Some((media, still.into_iter().chain([&sticker.sticker]).collect()))
        }
        MessageContent::MessageVideo(m) => Some(video_media(&m.video)),
        MessageContent::MessageAnimation(m) => {
            let still = m.animation.thumbnail.as_ref().and_then(still_file);
            let film = Some(&m.animation.animation).filter(|file| is_light(file));
            Some((gif_media(&m.animation), still.into_iter().chain(film).collect()))
        }
        MessageContent::MessageDice(m) => {
            let state = m.final_state.as_ref().or(m.initial_state.as_ref())?;
            let DiceStickers::Regular(dice) = state else { return None };
            let sticker = &dice.sticker;
            let mut media = sticker_items(std::slice::from_ref(sticker)).remove(0).media();
            media.label = format!("{} {}", m.emoji, m.value);
            let still = media.motion.and_then(|_| still_thumbnail(sticker));
            Some((media, still.into_iter().chain([&sticker.sticker]).collect()))
        }
        MessageContent::MessageGift(m) => gift_media(Some(&m.gift.sticker)),
        MessageContent::MessageUpgradedGift(m) => {
            let (media, mut files) = gift_media(Some(&m.gift.model.sticker))?;
            // The symbol is strewn over the card.
            files.extend(still_thumbnail(&m.gift.symbol.sticker).or(Some(&m.gift.symbol.sticker.sticker)));
            Some((media, files))
        }
        MessageContent::MessageGiftedTon(m) => gift_media(m.sticker.as_ref()),
        MessageContent::MessageUpgradedGiftPurchaseOffer(m) => gift_media(Some(&m.gift.model.sticker)),
        MessageContent::MessageGiftedPremium(m) => gift_media(m.sticker.as_ref()),
        MessageContent::MessageGiftedStars(m) => gift_media(m.sticker.as_ref()),
        MessageContent::MessagePremiumGiftCode(m) => gift_media(m.sticker.as_ref()),
        MessageContent::MessageGame(m) => {
            let (media, file) = photo_media(&m.game.photo.sizes, &m.game.photo.minithumbnail)?;
            Some((media, vec![file]))
        }
        MessageContent::MessagePaidMedia(m) => crate::stars::post::first(m),
        MessageContent::MessageInvoice(m) => {
            let photo = m.product_info.photo.as_ref()?;
            let (media, file) = photo_media(&photo.sizes, &photo.minithumbnail)?;
            Some((media, vec![file]))
        }
        MessageContent::MessageVideoNote(m) => {
            let note = &m.video_note;
            let still = note.thumbnail.as_ref().and_then(still_file);
            let media = Media {
                kind: MediaKind::Circle,
                label: t("lng_in_dlg_video_message").into(),
                file: still.map_or(0, |file| file.id),
                full: still.map_or(0, |file| file.id),
                thumb: still.map_or(0, |file| file.id),
                motion: Some(note.video.id),
                clip: Some(Clip { file: note.video.id, seconds: note.duration }),
                width: note.length.max(1) as f32,
                height: note.length.max(1) as f32,
                preview: blurred(&note.minithumbnail),
                veiled: false,
            };
            let film = Some(&note.video).filter(|file| is_light(file));
            Some((media, still.into_iter().chain(film).collect()))
        }
        _ => None,
    }
}

pub fn photo_media<'a>(
    sizes: &'a [types::PhotoSize],
    mini: &Option<types::Minithumbnail>,
) -> Option<(Media, &'a types::File)> {
    let side = |s: &types::PhotoSize| s.width.max(s.height);
    let largest = sizes.iter().max_by_key(|s| side(s))?;
    let at_least = |wanted: i32| {
        sizes.iter().filter(|s| side(s) >= wanted).min_by_key(|s| side(s)).unwrap_or(largest)
    };
    // Enough for the 430px bubble on a scaled display without loading the original.
    let size = at_least(800);
    let media = Media {
        kind: MediaKind::Photo,
        label: t("lng_attach_photo").into(),
        file: size.photo.id,
        full: largest.photo.id,
        thumb: at_least(200).photo.id,
        motion: None,
        clip: None,
        width: largest.width as f32,
        height: largest.height as f32,
        preview: blurred(mini),
        veiled: false,
    };
    Some((media, &size.photo))
}

pub fn birthday(date: &types::Birthdate) -> String {
    crate::telegram::model::day_words(date.day, date.month, (date.year != 0).then_some(date.year))
}

pub fn section_filter(section: Section) -> SearchMessagesFilter {
    match section {
        Section::Photos => SearchMessagesFilter::Photo,
        Section::Videos => SearchMessagesFilter::Video,
        Section::Files => SearchMessagesFilter::Document,
        Section::Links => SearchMessagesFilter::Url,
        Section::Voices => SearchMessagesFilter::VoiceAndVideoNote,
        Section::Music => SearchMessagesFilter::Audio,
        Section::Gifs => SearchMessagesFilter::Animation,
        Section::Groups | Section::Stories | Section::OldStories | Section::Tunes | Section::Gifts => {
            SearchMessagesFilter::Empty
        }
    }
}

pub fn all_chats() -> Folder {
    Folder { id: ALL, name: t("lng_filters_all").into(), icon: folder_icon("All"), color: -1, links: false }
}

pub fn still_file(thumbnail: &types::Thumbnail) -> Option<&types::File> {
    matches!(
        thumbnail.format,
        ThumbnailFormat::Jpeg | ThumbnailFormat::Png | ThumbnailFormat::Webp
    )
    .then_some(&thumbnail.file)
}

pub fn total_size(file: &types::File) -> i64 {
    file.size.max(file.expected_size)
}

/// Small enough to be downloaded without asking.
pub fn is_light(file: &types::File) -> bool {
    total_size(file) <= 10 << 20
}

/// A voice message or file, and what to download at once.
pub fn content_card(content: &MessageContent) -> Option<(Card, Option<&types::File>)> {
    match content {
        MessageContent::MessageVoiceNote(m) => {
            let note = &m.voice_note;
            let shape = BASE64_STANDARD.decode(&note.waveform).unwrap_or_default();
            let kind = CardKind::Voice {
                seconds: note.duration,
                shape: crate::media::voice::waveform(&shape),
                heard: m.is_listened,
            };
            let card = Card { file: note.voice.id, size: total_size(&note.voice), kind };
            Some((card, Some(&note.voice).filter(|file| is_light(file))))
        }
        // Music that was sent as a file
        MessageContent::MessageDocument(m) if m.document.mime_type.starts_with("audio/") => {
            let file = &m.document.document;
            let name = m.document.file_name.clone();
            let kind = CardKind::Song { name, seconds: 0, cover: None };
            Some((Card { file: file.id, size: total_size(file), kind }, None))
        }
        MessageContent::MessageDocument(m) => {
            let (paper, file) = (&m.document, &m.document.document);
            let name = if paper.file_name.is_empty() { t("lng_attach_file").into() } else { paper.file_name.clone() };
            let small = paper.thumbnail.as_ref().and_then(|small| Some((small, still_file(small)?)));
            let thumb = small.map(|(small, still)| {
                Box::new(Media {
                    kind: MediaKind::Photo,
                    label: String::new(),
                    file: still.id,
                    full: 0,
                    thumb: still.id,
                    motion: None,
                    clip: None,
                    width: small.width as f32,
                    height: small.height as f32,
                    preview: blurred(&paper.minithumbnail),
                    veiled: false,
                })
            });
            Some((Card { file: file.id, size: total_size(file), kind: CardKind::Document { name, thumb } }, small.map(|(_, still)| still)))
        }
        MessageContent::MessageAudio(m) => Some(song(&m.audio)),
        _ => None,
    }
}

pub fn song(audio: &types::Audio) -> (Card, Option<&types::File>) {
    let name = match (audio.performer.as_str(), audio.title.as_str()) {
        (_, "") => audio.file_name.clone(),
        ("", title) => title.into(),
        (performer, title) => format!("{performer} – {title}"),
    };
    let name = if name.is_empty() { t("own_audio_file").into() } else { name };
    let cover = audio.album_cover_thumbnail.as_ref().and_then(still_file);
    let kind = CardKind::Song { name, seconds: audio.duration, cover: cover.map(|file| file.id) };
    (Card { file: audio.audio.id, size: total_size(&audio.audio), kind }, cover)
}

/// The text shown in the bubble: the caption when the picture or file itself is shown.
pub fn bubble_text(content: &MessageContent, has_media: bool) -> String {
    match content {
        MessageContent::MessagePhoto(m) if has_media => m.caption.text.clone(),
        MessageContent::MessageVideo(m) if has_media => m.caption.text.clone(),
        MessageContent::MessageAnimation(m) if has_media => m.caption.text.clone(),
        MessageContent::MessageVoiceNote(m) if has_media => m.caption.text.clone(),
        MessageContent::MessageDocument(m) if has_media => m.caption.text.clone(),
        MessageContent::MessageAudio(m) if has_media => m.caption.text.clone(),
        MessageContent::MessageVideoNote(_) if has_media => String::new(),
        MessageContent::MessageSticker(_) if has_media => String::new(),
        MessageContent::MessageDice(_) if has_media => String::new(),
        MessageContent::MessagePaidMedia(m) if has_media => m.caption.text.clone(),
        _ => content_text(content),
    }
}

pub fn content_text(content: &MessageContent) -> String {
    let captioned = |label: &str, caption: &types::FormattedText| {
        if caption.text.is_empty() { label.to_string() } else { format!("{label}, {}", caption.text) }
    };
    match content {
        MessageContent::MessageText(m) => m.text.text.clone(),
        MessageContent::MessageAnimatedEmoji(m) => m.emoji.clone(),
        MessageContent::MessageSticker(m) => say("own_sticker", &[("emoji", &m.sticker.emoji)]),
        MessageContent::MessagePhoto(m) => captioned(t("lng_attach_photo"), &m.caption),
        MessageContent::MessageVideo(m) => captioned(t("lng_group_call_video"), &m.caption),
        MessageContent::MessageAnimation(m) => captioned("GIF", &m.caption),
        MessageContent::MessageVoiceNote(m) => captioned(t("lng_in_dlg_audio"), &m.caption),
        MessageContent::MessageDocument(m) => captioned(&m.document.file_name, &m.caption),
        MessageContent::MessageAudio(m) => captioned(t("own_audio_file"), &m.caption),
        MessageContent::MessageVideoNote(_) => t("lng_in_dlg_video_message").into(),
        MessageContent::MessagePoll(m) => format!("📊 {}", m.poll.question.text),
        MessageContent::MessageLocation(m) if m.live_period > 0 => t("lng_live_location").into(),
        MessageContent::MessageLocation(_) => t("lng_info_location_label").into(),
        MessageContent::MessageVenue(m) => m.venue.title.clone(),
        MessageContent::MessageContact(_) => t("lng_in_dlg_contact").into(),
        MessageContent::MessageExpiredPhoto => t("own_the_photo_has_expired").into(),
        MessageContent::MessageExpiredVideo => t("own_the_video_has_expired").into(),
        MessageContent::MessageExpiredVideoNote => t("own_the_video_message_has").into(),
        MessageContent::MessageExpiredVoiceNote => t("own_the_voice_message_has").into(),
        MessageContent::MessageChatSetMessageAutoDeleteTime(m) => match m.message_auto_delete_time {
            0 => t("own_the_self_destruct_timer").into(),
            time => say("own_the_self_destruct_timer_2", &[("value", &crate::chats::secret::timer_name(time))]),
        },
        MessageContent::MessageGroupCall(_) => t("lng_confcall_join_title").into(),
        MessageContent::MessageCall(m) => {
            if m.is_video { t("own_video_call_2").into() } else { t("lng_profile_action_short_call").into() }
        }
        MessageContent::MessageVideoChatScheduled(m) => {
            say("own_a_video_chat_is", &[("value", &(crate::calls::group_call::begins(m.start_date as i64)))])
        }
        MessageContent::MessageVideoChatStarted(_) => t("own_a_video_chat_has").into(),
        MessageContent::MessageVideoChatEnded(m) => {
            say("own_the_video_chat_is", &[("value", &crate::telegram::model::duration(m.duration))])
        }
        MessageContent::MessageInviteVideoChatParticipants(_) => t("own_an_invitation_to_a").into(),
        MessageContent::MessageInvoice(m) => {
            let about = &m.product_info.description.text;
            [m.product_info.title.as_str(), about, &crate::stars::post::invoice_state(m)]
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        }
        MessageContent::MessagePaymentSuccessful(m) => {
            say("own_the_payment_went_through", &[("value", &crate::bots::pay::price(m.total_amount, &m.currency))])
        }
        MessageContent::MessageWebAppDataSent(m) => {
            say("own_the_data_from_was", &[("button_text", &m.button_text)])
        }
        _ => crate::telegram::events::words(content)
            .unwrap_or_else(|| t("own_this_message_is_not_supported").into()),
    }
}

/// `content_text` with what is in it: the caption stands at its end.
fn content_line(content: &MessageContent) -> (String, Vec<Entity>) {
    let line = content_text(content);
    let Some(own) = formatted(content).filter(|own| line.ends_with(&own.text)) else { return (line, Vec::new()) };
    let skip = line.len() - own.text.len();
    let moved = |entity: Entity| Entity { range: entity.range.start + skip..entity.range.end + skip, ..entity };
    let inside = requests::entities(&own).into_iter().map(moved).collect();
    (line, inside)
}

/// The text or caption of a message with its formatting.
fn formatted(content: &MessageContent) -> Option<types::FormattedText> {
    match content {
        MessageContent::MessagePaidMedia(m) => Some(m.caption.clone()),
        _ => editable(content),
    }
}

/// The text or caption of a message that has one to be edited.
pub fn editable(content: &MessageContent) -> Option<types::FormattedText> {
    match content {
        MessageContent::MessageText(m) => Some(m.text.clone()),
        MessageContent::MessageAnimatedEmoji(m) => {
            Some(types::FormattedText { text: m.emoji.clone(), entities: Vec::new() })
        }
        MessageContent::MessagePhoto(m) => Some(m.caption.clone()),
        MessageContent::MessageVideo(m) => Some(m.caption.clone()),
        MessageContent::MessageAnimation(m) => Some(m.caption.clone()),
        MessageContent::MessageVoiceNote(m) => Some(m.caption.clone()),
        MessageContent::MessageDocument(m) => Some(m.caption.clone()),
        MessageContent::MessageAudio(m) => Some(m.caption.clone()),
        _ => None,
    }
}

/// Puts the content of a message in place.
pub fn fill(message: &mut Message, content: &MessageContent) {
    message.media = content_media(content).map(|(media, _)| media);
    // What was told when it came stays when it is heard, until it is gone.
    message.vanishes = vanishes(content) || (message.vanishes && sees_or_hears(content));
    message.lively = lively(content).map(|(media, _)| media);
    message.card = content_card(content).map(|(card, _)| card);
    message.text = bubble_text(content, message.media.is_some() || message.card.is_some());
    message.entities = formatted(content)
        .filter(|text| text.text == message.text)
        .map(|text| requests::entities(&text))
        // What has no picture to show is told of by a word before the caption.
        .unwrap_or_else(|| content_line(content).1);
    if let MessageContent::MessageCall(m) = content {
        let kind = crate::calls::call::note(m, message.out);
        message.card = Some(Card { file: 0, size: 0, kind });
        message.text.clear();
    }
    if let MessageContent::MessageGroupCall(m) = content {
        message.card = Some(Card { file: 0, size: 0, kind: crate::calls::call::group_note(m) });
        message.text.clear();
    }
    if let Some(card) = crate::messages::places::card(content) {
        message.card = Some(card);
        message.text.clear();
    }
    message.paid = match content {
        MessageContent::MessagePaidMedia(m) => Some(crate::stars::post::Paid::read(m)),
        _ => None,
    };
    // The names of the two sides stay when something is done with the gift.
    let with = message.gift.take().map(|told| told.with).unwrap_or_default();
    message.gift = crate::gifts::Told::read(content).map(|told| crate::gifts::Told { with, ..told });
    message.page = crate::messages::previews::page(content).map(|(page, _)| page);
    message.poll = None;
    message.story = None;
    if let MessageContent::MessageStory(m) = content {
        message.story = Some((m.story_poster_chat_id, m.story_id));
    }
    message.tasks = None;
    if let MessageContent::MessageChecklist(m) = content {
        message.tasks = Some(crate::messages::tasks::Tasks::new(&m.list));
        message.text.clear();
    }
    if let MessageContent::MessagePoll(m) = content {
        message.poll = Some(requests::poll(&m.poll));
        message.text.clear();
    }
    message.raffle = crate::premium::giveaway::Raffle::read(content).map(Box::new);
    if message.raffle.is_some() {
        message.text.clear();
    }
}

/// HistoryItem::forbidsForward. TDLib also does not let a picture be saved
/// that disappears, but the words under it may be copied.
pub fn is_kept(message: &types::Message) -> bool {
    !message.can_be_saved && message.self_destruct_type.is_none()
}

pub fn convert(m: &types::Message, chats: &[Chat], people: &HashMap<i64, Person>) -> Message {
    {
        let (sender_id, sender) = match &m.sender_id {
            MessageSender::User(u) => {
                (u.user_id, people.get(&u.user_id).map(|u| u.name.clone()))
            }
            MessageSender::Chat(s) => (
                s.chat_id,
                chats.iter().find(|chat| chat.id == s.chat_id).map(|chat| chat.title.clone()),
            ),
        };
        let reply = match &m.reply_to {
            Some(MessageReplyTo::Message(r)) => {
                let original = chats
                    .iter()
                    .find(|chat| chat.id == m.chat_id && chat.id == r.chat_id)
                    .and_then(|chat| chat.messages.iter().find(|o| o.id == r.message_id));
                let quote = match &r.quote {
                    Some(q) => Some((q.text.text.clone(), requests::entities(&q.text))),
                    None => r.content.as_ref().map(content_line),
                };
                let mut reply = original.map_or_else(
                    || Reply {
                        message_id: r.message_id,
                        author_id: r.chat_id,
                        author: t("lng_reply_header_short").into(),
                        text: t("lng_community_chat_loading").into(),
                        custom: Vec::new(),
                        quote: None,
                        // Messages of other chats come with their content instead.
                        loaded: r.chat_id != m.chat_id,
                    },
                    Message::as_reply,
                );
                if let Some((line, inside)) = quote {
                    (reply.text, reply.custom) = crate::telegram::model::covered(&line.replace('\n', " "), &inside);
                    reply.quote = r.quote.as_ref().map(|q| q.position);
                }
                Some(reply)
            }
            _ => None,
        };
        let mut message = Message {
            id: m.id,
            out: m.is_outgoing,
            sender_id,
            sender: sender.unwrap_or_default(),
            date: m.date as i64,
            edited: m.edit_date as i64,
            pinned: m.is_pinned,
            origin: m.forward_info.as_ref().map(|info| {
                crate::messages::forward::origin(info, |id| {
                    let chat = || chats.iter().find(|chat| chat.id == id);
                    people
                        .get(&id)
                        .map(|person| person.name.clone())
                        .or_else(|| chat().map(|chat| chat.title.clone()))
                })
            }),
            written: m.forward_info.as_ref().map(|info| (info.date as i64, info.source.as_ref().map_or(0, |s| s.date as i64))),
            reply,
            buttons: requests::buttons(&m.reply_markup),
            reactions: requests::reactions(&m.interaction_info),
            comments: requests::comments(&m.interaction_info).filter(|_| m.is_channel_post),
            replies: requests::comments(&m.interaction_info).filter(|_| !m.is_channel_post).unwrap_or_default(),
            given: given(&m.interaction_info),
            thread: requests::thread_of(&m.topic_id),
            album: m.media_album_id,
            effect: m.effect_id,
            kept: is_kept(m),
            vanishes: goes_soon(&m.self_destruct_type),
            deletes: m.auto_delete_in > 0.,
            way: match &m.sending_state {
                None => crate::telegram::model::Way::Sent,
                Some(tdlib_rs::enums::MessageSendingState::Pending(_)) => crate::telegram::model::Way::Sending,
                Some(tdlib_rs::enums::MessageSendingState::Failed(_)) => crate::telegram::model::Way::Failed,
            },
            via: people
                .get(&m.via_bot_user_id)
                .map(|bot| bot.username.clone())
                .unwrap_or_default(),
            ..Message::default()
        };
        fill(&mut message, &m.content);
        let known = |id: i64| {
            let chat = || chats.iter().find(|chat| chat.id == id);
            people
                .get(&id)
                .map(|person| person.name.clone())
                .or_else(|| chat().map(|chat| chat.title.clone()))
        };
        if let Some(told) = &mut message.gift {
            let id = told.other(m.is_outgoing);
            let first = people.get(&id).map(|person| person.first.clone()).filter(|name| !name.is_empty());
            told.with = first.or_else(|| known(id)).unwrap_or_default();
        }
        let said = |id: i64| {
            let chat = chats.iter().find(|chat| chat.id == m.chat_id)?;
            chat.messages.iter().find(|message| message.id == id).map(Message::preview)
        };
        let scene = crate::telegram::events::Scene {
            name: &message.sender,
            id: sender_id,
            out: m.is_outgoing && !m.is_channel_post,
            channel: m.is_channel_post,
            names: &known,
            said: &said,
        };
        if let Some((text, target)) = crate::telegram::events::line(&m.content, &scene) {
            (message.text, message.service) = (text, Some(target));
            message.entities.clear();
        } else if crate::telegram::events::is_quiet(&m.content) {
            message.service = Some(0);
        }
        if let Some((text, target)) = crate::suggest::said(m, chats, people) {
            (message.text, message.service) = (text.replace("**", ""), Some(target));
            message.decided = Some(text).filter(|_| crate::suggest::is_decision(&m.content));
            message.entities.clear();
        }
        message.sold = (m.is_paid_star_suggested_post || m.is_paid_ton_suggested_post).then_some(m.is_paid_ton_suggested_post);
        if let Some(offer) = m.suggested_post_info.as_ref().map(crate::suggest::Offer::read) {
            message.buttons.extend(offer.buttons());
            message.offer = Some(offer);
        }
        message.sums = !m.summary_language_code.is_empty();
        if m.is_channel_post && message.service.is_none() {
            message.views = m.interaction_info.as_ref().map_or(0, |info| info.view_count);
            (message.repliers, message.fresh_comments) = repliers(&m.interaction_info);
            message.signature = m.author_signature.clone();
            message.fact = m.fact_check.as_ref().and_then(crate::messages::hush::fact);
        }
        if let MessageContent::MessageInvoice(invoice) = &m.content {
            message.entities.push(Entity {
                range: 0..invoice.product_info.title.len(),
                kind: crate::messages::rich::Kind::Bold,
            });
            crate::stars::post::name_receipt(invoice, &mut message.buttons);
            if message.buttons.is_empty() {
                let price = crate::bots::pay::price(invoice.total_amount, &invoice.currency);
                message.buttons.push(vec![crate::telegram::model::Button {
                    text: say("own_pay_2", &[("price", &price)]),
                    look: crate::telegram::model::ButtonLook::Usual,
                    press: crate::telegram::model::Press::Buy,
                }]);
            }
        }
        message
    }
}

/// Who has given each reaction to a message
pub fn given(info: &Option<types::MessageInteractionInfo>) -> Vec<(ReactionKind, Vec<i64>)> {
    let found = info.as_ref().and_then(|info| info.reactions.as_ref());
    let all = found.into_iter().flat_map(|found| &found.reactions);
    let known = all.filter(|reaction| !reaction.recent_sender_ids.is_empty());
    known.map(|one| (requests::reaction_kind(&one.r#type), one.recent_sender_ids.iter().map(who).collect())).collect()
}

/// The last ones who commented a post, and areCommentsUnread
pub fn repliers(info: &Option<types::MessageInteractionInfo>) -> (Vec<i64>, bool) {
    let Some(info) = info.as_ref().and_then(|info| info.reply_info.as_ref()) else { return Default::default() };
    let (read, last) = (info.last_read_inbox_message_id, info.last_message_id);
    // kMaxRecentRepliers
    (info.recent_replier_ids.iter().map(who).take(3).collect(), read > 0 && last > read)
}

/// `usual` is what the user has chosen for all chats of this kind.
pub fn is_muted(settings: &types::ChatNotificationSettings, usual: bool) -> bool {
    if settings.use_default_mute_for { usual } else { settings.mute_for > 0 }
}

pub fn list_of(folder: i32) -> ChatList {
    match folder {
        ALL => ChatList::Main,
        ARCHIVE => ChatList::Archive,
        id => ChatList::Folder(types::ChatListFolder { chat_folder_id: id }),
    }
}

pub fn apply_position(chat: &mut Chat, position: &types::ChatPosition) {
    let folder = match &position.list {
        ChatList::Main => ALL,
        ChatList::Archive => ARCHIVE,
        ChatList::Folder(folder) => folder.chat_folder_id,
    };
    chat.place(folder, position.order, position.is_pinned);
    if folder == ALL {
        use tdlib_rs::enums::ChatSource;
        chat.promo = position.source.as_ref().map(|source| match source {
            ChatSource::MtprotoProxy => crate::telegram::model::Promo::Proxy,
            ChatSource::PublicServiceAnnouncement(news) => crate::telegram::model::Promo::News(news.text.clone()),
        });
    }
}

pub fn members(count: i32, channel: bool) -> String {
    let forms = if channel {
        "own_word_subscribers"
    } else {
        "own_word_members"
    };
    match count {
        0 => if channel { t("lng_channel_badge") } else { t("lng_group_status") }.into(),
        n => format!("{n} {}", crate::kit::lang::word(n, forms)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdlib_rs::enums::TextEntityType;

    #[test]
    fn what_plays_once_is_known_until_it_is_gone() {
        let voice = || MessageContent::MessageVoiceNote(Default::default());
        let timer = |time| MessageSelfDestructType::Timer(types::MessageSelfDestructTypeTimer { self_destruct_time: time });
        assert!(goes_soon(&Some(MessageSelfDestructType::Immediately)) && goes_soon(&Some(timer(60))));
        assert!(!goes_soon(&None) && !goes_soon(&Some(timer(3600))));
        let mut message = Message { vanishes: true, ..Message::default() };
        fill(&mut message, &MessageContent::MessageContactRegistered);
        assert!(!message.vanishes, "only what is seen or heard goes");
        message.vanishes = true;
        // It comes, and then it is heard.
        fill(&mut message, &voice());
        fill(&mut message, &voice());
        assert!(message.vanishes);
        fill(&mut message, &MessageContent::MessageExpiredVoiceNote);
        assert!(!message.vanishes);
    }

    #[test]
    fn what_a_caption_hides_stays_hidden_after_the_name_of_the_photo() {
        let spoiler = types::TextEntity { offset: 2, length: 3, r#type: TextEntityType::Spoiler };
        let caption = types::FormattedText { text: "в лес".into(), entities: vec![spoiler] };
        let photo = MessageContent::MessagePhoto(types::MessagePhoto { caption, ..Default::default() });
        let (line, inside) = content_line(&photo);
        assert_eq!(line, "Фотография, в лес");
        assert_eq!(crate::telegram::model::covered(&line, &inside).0, "Фотография, в ▚▚▚");
        assert_eq!(content_line(&MessageContent::MessageExpiredPhoto).1, []);
        // So does the caption of what is paid for.
        let MessageContent::MessagePhoto(photo) = photo else { unreachable!() };
        let preview = types::PaidMediaPreview {
            minithumbnail: Some(types::Minithumbnail { width: 8, height: 8, data: String::new() }),
            ..Default::default()
        };
        let paid = MessageContent::MessagePaidMedia(types::MessagePaidMedia {
            caption: photo.caption,
            media: vec![tdlib_rs::enums::PaidMedia::Preview(preview)],
            ..Default::default()
        });
        let mut message = Message::default();
        fill(&mut message, &paid);
        assert!(!message.covered().contains("лес"), "{}", message.covered());
    }
}
