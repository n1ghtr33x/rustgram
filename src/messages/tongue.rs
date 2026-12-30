//! Languages: which one a text is in and what they are called. Windows knows
//! both: its Extended Linguistic Services and its list of locales.

use std::{ffi::c_void, ptr, sync::OnceLock};

/// TranslationLanguagesList of choose_language_box.cpp, as Telegram names them
pub const ALL: [&str; 81] = [
    "en", "ar", "be", "ca", "zh", "nl", "fr", "de", "id", "it", "ja", "ko", "pl", "pt", "ru", "es", "uk", //
    "af", "sq", "am", "hy", "az", "eu", "bs", "bg", "my", "hr", "cs", "da", "eo", "et", "fi", "gd", "gl", "ka",
    "el", "gu", "ha", "he", "hu", "is", "ig", "ga", "kk", "rw", "ku", "lo", "lv", "lt", "lb", "mk", "mg", "ms",
    "mt", "mi", "mn", "ne", "ps", "fa", "ro", "sr", "sn", "sd", "si", "sk", "sl", "so", "su", "sw", "sv", "tg",
    "tt", "te", "th", "tr", "tk", "ur", "uz", "vi", "cy", "fy",
];

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

/// ELS_GUID_LANGUAGE_DETECTION
const DETECTION: Guid = Guid(0xcf7e00b1, 0x909b, 0x4d95, [0xa8, 0xf4, 0x61, 0x1f, 0x7c, 0x37, 0x77, 0x02]);

/// MAPPING_ENUM_OPTIONS; what is wanted is told by `guid` alone.
#[repr(C)]
struct Wanted {
    size: usize,
    words: [*const u16; 7],
    guid: *const Guid,
    flags: u32,
}

/// The beginning of MAPPING_DATA_RANGE
#[repr(C)]
struct Found {
    start: u32,
    end: u32,
    about: *const u16,
    about_length: u32,
    data: *const u16,
    bytes: u32,
}

/// MAPPING_PROPERTY_BAG
#[repr(C)]
struct Bag {
    size: usize,
    ranges: *const Found,
    count: u32,
    data: *mut c_void,
    data_size: u32,
    own: *mut c_void,
    own_size: u32,
    context: *mut c_void,
}

#[link(name = "elscore", kind = "raw-dylib")]
unsafe extern "system" {
    fn MappingGetServices(wanted: *const Wanted, services: *mut *mut c_void, count: *mut u32) -> i32;
    fn MappingRecognizeText(
        service: *mut c_void,
        text: *const u16,
        length: u32,
        index: u32,
        options: *const c_void,
        bag: *mut Bag,
    ) -> i32;
    fn MappingFreePropertyBag(bag: *mut Bag) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, length: i32) -> i32;
}

/// The language of a text by its two letters, if it can be told.
pub fn of(text: &str) -> Option<String> {
    let has = |letters: &str| text.chars().any(|letter| letters.contains(letter));
    // Windows often takes the neighbours of Russian for it.
    match () {
        _ if has("ўЎ") => Some("be".into()),
        _ if has("їєґіЇЄҐІ") && !has("әғқңөұүһ") => Some("uk".into()),
        _ => told(text),
    }
}

fn told(text: &str) -> Option<String> {
    // It is found once and kept, an address that is good in any thread.
    static SERVICE: OnceLock<usize> = OnceLock::new();
    let service = *SERVICE.get_or_init(|| {
        let (mut services, mut count) = (ptr::null_mut(), 0);
        let size = size_of::<Wanted>();
        let wanted = Wanted { size, words: [ptr::null(); 7], guid: &DETECTION, flags: 0 };
        // SAFETY: the struct mirrors MAPPING_ENUM_OPTIONS and lives through the call.
        let done = unsafe { MappingGetServices(&wanted, &mut services, &mut count) };
        if done == 0 && count > 0 { services as usize } else { 0 }
    });
    // Enough to tell, and it is asked for whenever a menu opens.
    let text: Vec<u16> = text.encode_utf16().take(1000).collect();
    if service == 0 || text.is_empty() {
        return None;
    }
    // SAFETY: a bag of zeroes with its size is what the function wants to
    // fill. What it found is read before the bag is given back: the names of
    // languages, the likeliest first, each with a zero at its end.
    unsafe {
        let mut bag = Bag { size: size_of::<Bag>(), ..std::mem::zeroed() };
        let service = service as *mut c_void;
        if MappingRecognizeText(service, text.as_ptr(), text.len() as u32, 0, ptr::null(), &mut bag) != 0 {
            return None;
        }
        let name = (bag.count > 0 && !bag.ranges.is_null()).then(|| &*bag.ranges).filter(|found| !found.data.is_null());
        let name = name.map(|found| {
            let names = std::slice::from_raw_parts(found.data, found.bytes as usize / 2);
            String::from_utf16_lossy(names.split(|unit| *unit == 0).next().unwrap_or_default())
        });
        MappingFreePropertyBag(&mut bag);
        let name = name?.split('-').next().unwrap_or_default().to_string();
        (!name.is_empty()).then_some(name)
    }
}

/// Whether what is looked for begins the own name of a language, or the one
/// that it has in the language of the interface: Row::filtered.
pub fn found(query: &str, code: &str) -> bool {
    const ENGLISH: u32 = 0x1001; // LOCALE_SENGLISHLANGUAGENAME
    let known = crate::kit::lang::maybe(&format!("cloud_lng_language_{code}"));
    let known = known.map_or_else(|| called(code, ENGLISH), String::from);
    let query = query.trim().to_lowercase();
    [name(code), known].iter().any(|name| name.to_lowercase().starts_with(&query))
}

/// What the people who speak it call a language
pub fn name(code: &str) -> String {
    const NATIVE: u32 = 4; // LOCALE_SNATIVELANGUAGENAME
    called(code, NATIVE)
}

/// What Windows calls a language
fn called(code: &str, kind: u32) -> String {
    let locale: Vec<u16> = code.encode_utf16().chain([0]).collect();
    let mut data = [0u16; 86];
    // SAFETY: the name ends with a zero, and the length is that of the array.
    let length = unsafe { GetLocaleInfoEx(locale.as_ptr(), kind, data.as_mut_ptr(), data.len() as i32) };
    let name = String::from_utf16_lossy(&data[..(length.max(1) - 1) as usize]);
    let mut letters = name.chars();
    match letters.next() {
        // Georgian has capital letters that nobody begins a word with.
        Some(first) if first < 'ა' => first.to_uppercase().chain(letters).collect(),
        Some(_) => name,
        None => code.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_tells_languages_apart() {
        let texts = [
            ("en", "How are you doing today, my friend?"),
            ("de", "Ich habe heute leider keine Zeit für dich"),
            ("fr", "Je ne sais pas ce que nous allons faire demain"),
            ("ru", "Сегодня хорошая погода, пойдём гулять в парк"),
            ("uk", "Сьогодні гарна погода, ходімо гуляти до парку"),
            ("be", "Сёння добрае надвор'е, хадзем у парк, сябры мае, ў добры час"),
        ];
        for (code, text) in texts {
            assert_eq!(of(text).as_deref(), Some(code), "{text}");
        }
        assert_eq!(of(""), None);
    }

    #[test]
    fn every_language_has_a_name() {
        assert_eq!(name("ru"), "Русский");
        assert_eq!(name("en"), "English");
        // It is found by the beginning of its own name or of the other one.
        assert!(found(" НЕМ", "de") && found("deu", "de") && found("", "de") && !found("мец", "de"));
        for code in ALL {
            assert!(!name(code).is_empty() && name(code) != code, "{code}");
        }
    }
}
