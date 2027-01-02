//! A theme from a file: `.tdesktop-theme`, which is an archive with colours and
//! a picture or the colours alone, and `.tdesktop-palette`. Such files come
//! from strangers. Of an archive only the two known entries are read, by their
//! names and never to a path of that name, and no more of them than Telegram
//! Desktop takes. Of the colours only those that the palette has are kept, as
//! plain numbers, so that a copy of one's own holds nothing else.
//! window/themes/window_theme.cpp

use super::{BASE, COLORS, Raw, Rgba, Themes, parse, plain, resolve};
use crate::kit::backdrop::Paper;
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{LazyLock, RwLock},
};

/// kThemeFileSizeLimit, kThemeSchemeSizeLimit and kThemeBackgroundSizeLimit
const WHOLE: u64 = 5 * 1024 * 1024;
const SCHEME: u64 = 1024 * 1024;
const PICTURE: u64 = 4 * 1024 * 1024;
/// kBackgroundSizeLimit, in points
const POINTS: u64 = 25 * 1024 * 1024;
/// What an archive of a theme may have in it at all
const ENTRIES: usize = 64;
/// The letters of a name that are shown
const NAME: usize = 64;

/// The colours of the themes from files that lie over that of the day and
/// over that of the night
static OVER: RwLock<[Option<String>; 2]> = RwLock::new([None, None]);

thread_local! {
    /// The theme that is tried. There is one for the whole program, as there
    /// is one set of colours. It lies over what the settings say, and they know
    /// nothing of it until the user keeps it.
    static TRIAL: RefCell<Option<Trial>> = const { RefCell::new(None) };
}

#[derive(Clone)]
pub struct Trial {
    pub own: Rc<Own>,
    pub night: bool,
    /// The wallpaper that came with it, by its whole path
    pub paper: Option<Paper>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    pub name: String,
    /// `name: #rrggbbaa;` in every line
    pub colors: String,
    /// The bytes of a PNG or JPEG, and whether it is laid out like tiles
    pub picture: Option<(Vec<u8>, bool)>,
}

/// Whether a file with such a name is a theme
pub fn is_theme(name: &str) -> bool {
    let name = name.to_lowercase();
    name.ends_with(".tdesktop-theme") || name.ends_with(".tdesktop-palette")
}

pub fn open(path: &Path) -> Option<Own> {
    let bytes = read(path, WHOLE)?;
    let stem = path.file_stem()?.to_string_lossy();
    let (colors, picture) = match entries(&bytes) {
        Some(entries) => {
            let one = |name: &str, most: u64| {
                // kCaseInsensitive
                let entry = entries.iter().find(|entry| entry.name.eq_ignore_ascii_case(name.as_bytes()))?;
                unpack(&bytes, entry, most)
            };
            let colors = one("colors.tdesktop-theme", SCHEME).or_else(|| one("colors.tdesktop-palette", SCHEME))?;
            // The order of loadBackground
            let names = [("background.jpg", false), ("background.png", false), ("tiled.jpg", true), ("tiled.png", true)];
            let has = |name: &str| entries.iter().any(|entry| entry.name.eq_ignore_ascii_case(name.as_bytes()));
            let picture = match names.into_iter().find(|(name, _)| has(name)) {
                Some((name, tiled)) => Some((one(name, PICTURE).filter(|bytes| fits(bytes))?.into_owned(), tiled)),
                None => None,
            };
            (colors, picture)
        }
        None => (Cow::Borrowed(&bytes[..]), None),
    };
    if colors.len() as u64 > SCHEME {
        return None;
    }
    Some(Own { picture, ..Own::of(&stem, std::str::from_utf8(&colors).ok()?)? })
}

/// A file, unless it is larger than that. The size is not asked for: it may grow.
fn read(path: &Path, most: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(most + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// Whether it is a picture of a kind that a theme may have, and not too large
/// for the memory. Nothing of it is decoded.
fn fits(bytes: &[u8]) -> bool {
    let format = image::guess_format(bytes);
    let known = matches!(format, Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg));
    let size = image::ImageReader::new(io::Cursor::new(bytes)).with_guessed_format().ok();
    let size = size.filter(|_| known).and_then(|reader| reader.into_dimensions().ok());
    size.is_some_and(|(w, h)| w > 0 && h > 0 && w as u64 * h as u64 <= POINTS)
}

// The archive. Only what themes need of a ZIP is read: no 64 bits, no parts, no passwords.

struct Entry<'a> {
    name: &'a [u8],
    method: u16,
    packed: usize,
    at: usize,
}

fn number(bytes: &[u8], at: usize, long: usize) -> Option<usize> {
    let part = bytes.get(at..at.checked_add(long)?)?;
    Some(part.iter().rev().fold(0, |sum, byte| sum << 8 | *byte as usize))
}

/// The table at the end of an archive, or nothing if this is no archive
fn entries(bytes: &[u8]) -> Option<Vec<Entry<'_>>> {
    const END: usize = 22;
    // A comment of up to 64 KB may follow the end.
    let last = bytes.len().checked_sub(END)?;
    let first = last.saturating_sub(u16::MAX.into());
    let end = (first..=last).rev().find(|at| bytes[*at..].starts_with(b"PK\x05\x06"))?;
    let count = number(bytes, end + 10, 2)?.min(ENTRIES);
    let mut at = number(bytes, end + 16, 4)?;
    let mut found = Vec::new();
    for _ in 0..count {
        if !bytes.get(at..)?.starts_with(b"PK\x01\x02") {
            break;
        }
        let long = |field| number(bytes, at + field, 2);
        let (name, more) = (long(28)?, long(30)? + long(32)?);
        let entry = Entry {
            name: bytes.get(at + 46..at + 46 + name)?,
            method: long(10)? as u16,
            packed: number(bytes, at + 20, 4)?,
            at: number(bytes, at + 42, 4)?,
        };
        // What is locked with a password cannot be read.
        if long(8)? & 1 == 0 {
            found.push(entry);
        }
        at += 46 + name + more;
    }
    Some(found)
}

/// What an entry holds, if that is no more than `most`, whatever the archive says about it
fn unpack<'a>(bytes: &'a [u8], entry: &Entry, most: u64) -> Option<Cow<'a, [u8]>> {
    let head = bytes.get(entry.at..)?;
    if !head.starts_with(b"PK\x03\x04") {
        return None;
    }
    let from = 30 + number(head, 26, 2)? + number(head, 28, 2)?;
    let packed = head.get(from..from.checked_add(entry.packed)?)?;
    match entry.method {
        0 => (packed.len() as u64 <= most).then_some(packed.into()),
        8 => {
            let mut whole = Vec::new();
            flate2::read::DeflateDecoder::new(packed).take(most + 1).read_to_end(&mut whole).ok()?;
            (whole.len() as u64 <= most).then_some(whole.into())
        }
        _ => None,
    }
}

// The colours

/// The colours of a file that the palette has, or nothing if there are none.
/// Whatever is no colour is passed over.
fn cleaned(text: &str) -> Option<String> {
    let mut said = Raw::new();
    for line in uncommented(text).split(';') {
        if let Some((name, value)) = line.split_once(':') {
            said.insert(name.trim().to_string(), value.trim().to_string());
        }
    }
    let base = parse(BASE);
    // The place without a picture. Files know nothing of it.
    said.insert("chatBg".into(), "windowBg".into());
    let mut lines: Vec<String> = said
        .keys()
        .filter(|name| base.contains_key(*name) || *name == "chatBg")
        .filter_map(|name| {
            let ([r, g, b, a], _) = resolve(&base, &said, name, 0)?;
            Some(format!("{name}: #{r:02x}{g:02x}{b:02x}{a:02x};\n"))
        })
        .collect();
    lines.sort();
    (lines.len() > 1).then(|| lines.concat())
}

/// Without `// …` and `/* … */`
fn uncommented(text: &str) -> String {
    let mut left = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('/') {
        left.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        rest = match after.as_bytes().first() {
            Some(b'/') => after.find('\n').map_or("", |to| &after[to..]),
            Some(b'*') => after[1..].find("*/").map_or("", |to| &after[to + 3..]),
            _ => {
                left.push('/');
                after
            }
        };
    }
    left + rest
}

impl Own {
    /// The colours of a palette under that name
    pub fn of(name: &str, colors: &str) -> Option<Self> {
        let name = name.chars().filter(|c| !c.is_control()).take(NAME).collect();
        Some(Self { name, colors: cleaned(colors)?, picture: None })
    }

    /// All the colours, those of the file over the palette
    pub fn palette(&self) -> HashMap<String, Rgba> {
        plain(&[&self.colors])
    }
}

// What is on

/// Puts a theme over the one of the day or of the night, or takes it away.
pub fn put(night: bool, colors: Option<String>) {
    OVER.write().unwrap()[night as usize] = colors;
}

/// Tries a theme in place of the one that was tried before.
pub fn try_on(trial: Trial) {
    TRIAL.set(Some(trial));
}

/// Whether this theme is the one that is tried now
pub fn is_tried(own: &Rc<Own>) -> bool {
    TRIAL.with_borrow(|trial| trial.as_ref().is_some_and(|trial| Rc::ptr_eq(&trial.own, own)))
}

/// What was before is there again: whatever is tried goes, or only that theme.
pub fn take_off(own: Option<&Rc<Own>>) -> Option<Trial> {
    if own.is_some_and(|own| !is_tried(own)) {
        return None;
    }
    TRIAL.take()
}

/// The wallpaper that is tried by day or by night
pub fn tried_paper(night: bool) -> Option<Paper> {
    TRIAL.with_borrow(|trial| trial.as_ref().filter(|trial| trial.night == night)?.paper.clone())
}

/// The colours that are on now, if they come from a file
pub(super) fn colors(themes: Themes) -> Option<HashMap<String, Rgba>> {
    let tried = TRIAL.with_borrow(|trial| {
        let trial = trial.as_ref().filter(|trial| trial.night == themes.dark);
        trial.map(|trial| trial.own.palette())
    });
    if tried.is_some() {
        return tried;
    }
    let over = OVER.read().unwrap();
    let colors = over[themes.dark as usize].as_ref().filter(|_| themes.own())?;
    Some(plain(&[colors]))
}

pub fn file(folder: &Path, night: bool) -> PathBuf {
    folder.join(if night { "theme-night.tdesktop-palette" } else { "theme-day.tdesktop-palette" })
}

/// All the colours that are on, whatever theme they come from
pub fn now() -> BTreeMap<String, Rgba> {
    let part = |part: f32| (part * 255.).round() as u8;
    let color = |color: gpui::Hsla| {
        let color = gpui::Rgba::from(color);
        [part(color.r), part(color.g), part(color.b), part(color.a)]
    };
    COLORS.read().unwrap().iter().map(|(name, seen)| (name.clone(), color(*seen))).collect()
}

/// What a colour of the palette is for, in the words of `colors.palette`. They
/// are English there in every language.
pub fn about(name: &str) -> &'static str {
    static ABOUT: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
        let line = |line: &'static str| {
            let (name, rest) = line.split_once(':')?;
            Some((name.trim(), rest.split_once("//")?.1.trim()))
        };
        BASE.lines().filter_map(line).collect()
    });
    ABOUT.get(name).copied().unwrap_or_default()
}

/// PackTheme: the colours and the picture behind the chats in one archive.
/// Nothing in it is packed, as a picture would not get smaller.
pub fn pack(colors: &str, (picture, tiled): (&[u8], bool)) -> Vec<u8> {
    let png = matches!(image::guess_format(picture), Ok(image::ImageFormat::Png));
    let name = format!("{}.{}", if tiled { "tiled" } else { "background" }, if png { "png" } else { "jpg" });
    let (mut whole, mut table) = (Vec::new(), Vec::new());
    let files = [(name.as_str(), picture), ("colors.tdesktop-theme", colors.as_bytes())];
    for (name, bytes) in files {
        let mut sum = flate2::Crc::new();
        sum.update(bytes);
        let (at, size) = (whole.len() as u32, bytes.len() as u32);
        // Since version 1.0, as it is, at the first day that this format knows
        let mut about = vec![10, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
        about.extend([sum.sum(), size, size].map(u32::to_le_bytes).concat());
        about.extend([name.len() as u16, 0].map(u16::to_le_bytes).concat());
        whole.extend([b"PK\x03\x04", &about[..], name.as_bytes(), bytes].concat());
        table.extend([b"PK\x01\x02", &[10, 0][..], &about, &[0; 10], &at.to_le_bytes(), name.as_bytes()].concat());
    }
    let (at, size, count) = (whole.len() as u32, table.len() as u32, (files.len() as u16).to_le_bytes());
    whole.extend(table);
    whole.extend([b"PK\x05\x06", &[0; 4][..], &count, &count, &size.to_le_bytes(), &at.to_le_bytes(), &[0; 2]].concat());
    whole
}

/// A picture as it is, if a theme may have such a one
pub fn taken(path: &Path) -> Option<Vec<u8>> {
    read(path, PICTURE).filter(|bytes| fits(bytes))
}

/// The colours as a theme keeps them
pub fn text(colors: &BTreeMap<String, Rgba>) -> String {
    colors.iter().map(|(name, [r, g, b, a])| format!("{name}: #{r:02x}{g:02x}{b:02x}{a:02x};\n")).collect()
}

/// Gives a name another colour. The names that take theirs from it in the
/// palette go with it, as long as they look the same.
pub fn change(colors: &mut BTreeMap<String, Rgba>, name: &str, to: Rgba) {
    fn takes(base: &Raw, from: &str, name: &str, depth: usize) -> bool {
        let values = base.get(from).filter(|_| depth < 32).into_iter().flat_map(|value| value.split('|'));
        values.map(str::trim).any(|value| value == name || takes(base, value, name, depth + 1))
    }
    let Some(was) = colors.insert(name.into(), to) else { return };
    let base = parse(BASE);
    for (other, color) in colors.iter_mut().filter(|(_, color)| **color == was) {
        if takes(&base, other, name, 0) {
            *color = to;
        }
    }
}

/// Writes a theme down beside the settings, for the next start.
pub fn keep(folder: &Path, night: bool, colors: &str) -> io::Result<()> {
    crate::app::layout::write_whole(&file(folder, night), colors)
}

/// Reads the themes from files that the settings name, with the same care as
/// for the first time. One that is gone is no longer named.
pub fn start(folder: &Path, themes: &mut Themes) {
    for night in [false, true] {
        let named = &mut themes.files[night as usize];
        let colors = named.then(|| read(&file(folder, night), SCHEME)).flatten();
        let colors = colors.and_then(|bytes| cleaned(std::str::from_utf8(&bytes).ok()?));
        *named = colors.is_some();
        put(night, colors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn comments_are_left_out() {
        for (text, left) in [
            ("a: b; // c: d;\ne: f;", "a: b; \ne: f;"),
            ("a/* b\n*/c /*/ d */ e/f/", "ac  e/f/"),
            ("a // b", "a "),
            ("a /* b", "a "),
            ("/", "/"),
            ("*/ a", "*/ a"),
        ] {
            assert_eq!(uncommented(text), left, "{text}");
        }
    }

    /// An archive as others make it, with a lie about the unpacked size
    fn archive(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let (mut whole, mut table) = (Vec::new(), Vec::new());
        for (name, bytes, packed) in files {
            let mut data = bytes.to_vec();
            if *packed {
                let mut to = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
                to.write_all(bytes).unwrap();
                data = to.finish().unwrap();
            }
            let at = whole.len() as u32;
            let method = if *packed { 8u16 } else { 0 };
            let sizes = [0, data.len() as u32, 7].map(u32::to_le_bytes).concat();
            let long = (name.len() as u16).to_le_bytes();
            whole.extend([&b"PK\x03\x04"[..], &[20, 0, 0, 0], &method.to_le_bytes(), &[0; 4], &sizes, &long, &[0; 2]].concat());
            whole.extend([name.as_bytes(), &data].concat());
            table.extend([&b"PK\x01\x02"[..], &[20, 0, 20, 0, 0, 0], &method.to_le_bytes(), &[0; 4], &sizes, &long].concat());
            table.extend([&[0; 12][..], &at.to_le_bytes(), name.as_bytes()].concat());
        }
        let (at, count) = (whole.len() as u32, files.len() as u16);
        whole.extend(&table);
        whole.extend([&b"PK\x05\x06"[..], &[0; 4], &count.to_le_bytes(), &count.to_le_bytes()].concat());
        whole.extend([&(table.len() as u32).to_le_bytes()[..], &at.to_le_bytes(), &[0; 2]].concat());
        whole
    }

    fn opened(name: &str, bytes: &[u8]) -> Option<Own> {
        let folder = std::env::temp_dir().join(format!("rustgram-theme-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Мой цвет.tdesktop-theme");
        fs::write(&path, bytes).unwrap();
        let own = open(&path);
        // Nothing but the file itself was written anywhere near.
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
        own
    }

    fn picture() -> Vec<u8> {
        let mut bytes = io::Cursor::new(Vec::new());
        image::RgbImage::new(4, 3).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    const COLORS: &str = "/* mine: */ windowBg: #102030; // dark\nmine: #11223344;windowFg: mine;\r\n\
        windowBgOver: #zzz; windowBoldFg: windowBoldFg; ../../evil: #000000; windowSubTextFg: windowBg; броня: #fff";

    #[test]
    fn only_colours_of_the_palette_are_taken() {
        let lines = "chatBg: #102030ff;\nwindowBg: #102030ff;\nwindowFg: #11223344;\nwindowSubTextFg: #102030ff;\n";
        assert_eq!(cleaned(COLORS).as_deref(), Some(lines));
        // What was cleaned stays as it is, and leaves no colour out.
        assert_eq!(cleaned(lines).as_deref(), Some(lines));
        let own = Own { colors: lines.into(), ..Own::default() };
        let (all, base) = (own.palette(), plain(&[]));
        assert!(base.keys().all(|name| all.contains_key(name)));
        assert_eq!(all["windowFg"], [0x11, 0x22, 0x33, 0x44]);
        for nothing in ["", ";;;", ":", "a:b;b:a;", "/*", "//", "windowBg", "windowBg: windowBg;", "mine: #ffffff;"] {
            assert_eq!(cleaned(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn what_is_packed_opens_again() {
        let lines = cleaned(COLORS).unwrap();
        for tiled in [false, true] {
            let whole = pack(&lines, (&picture(), tiled));
            let own = opened(if tiled { "tiled" } else { "packed" }, &whole).unwrap();
            assert_eq!((own.colors.as_str(), own.picture), (lines.as_str(), Some((picture(), tiled))));
        }
        // The sum that every reader of archives checks
        let whole = pack("", (b"123456789", false));
        assert_eq!(whole[14..18], 0xcbf4_3926u32.to_le_bytes());
        assert_eq!(whole[30..39 + 14], *b"background.jpg123456789");
        assert_eq!(about("windowBg"), "white: fallback for background");
        assert_eq!(about("no such colour"), "");
    }

    #[test]
    fn an_archive_gives_only_what_it_is_asked_for() {
        let (picture, colors) = (picture(), COLORS.as_bytes());
        let own = opened("good", &archive(&[
            ("../../evil.exe", b"MZ", false),
            ("COLORS.tdesktop-theme", colors, true),
            ("tiled.png", &picture, false),
        ]));
        let own = own.unwrap();
        assert_eq!((own.name.as_str(), own.picture), ("Мой цвет", Some((picture.clone(), true))));
        assert_eq!(own.colors, cleaned(COLORS).unwrap());
        assert_eq!(opened("plain", colors).map(|own| own.picture), Some(None));
        // A bomb, a picture that is none, no colours, half of a file
        let bomb = vec![b' '; SCHEME as usize + 1];
        assert_eq!(opened("bomb", &archive(&[("colors.tdesktop-theme", &bomb, true)])), None);
        let bad = archive(&[("colors.tdesktop-theme", colors, true), ("background.jpg", b"<svg/>", false)]);
        assert_eq!(opened("bad", &bad), None);
        assert_eq!(opened("none", &archive(&[("background.png", &picture, false)])), None);
        let good = archive(&[("colors.tdesktop-theme", colors, true), ("background.png", &picture, true)]);
        for cut in 0..good.len() {
            let _ = entries(&good[..cut]).map(|all| all.iter().map(|entry| unpack(&good[..cut], entry, SCHEME)).count());
            // Every byte may be wrong as well.
            let mut wrong = good.clone();
            wrong[cut] ^= 0xff;
            let _ = entries(&wrong).map(|all| all.iter().map(|entry| unpack(&wrong, entry, SCHEME)).count());
        }
        assert_eq!(opened("large", &vec![b' '; WHOLE as usize + 1]), None);
        assert!(!fits(b"GIF89a\x01\x00\x01\x00") && fits(&picture));
    }

    #[test]
    fn a_colour_changes_with_those_that_take_it() {
        let mut colors: BTreeMap<String, Rgba> = plain(&[]).into_iter().collect();
        let before = colors.clone();
        assert_eq!(cleaned(&text(&colors)).unwrap().lines().count(), colors.len() + 1, "chatBg is added");
        let to = [1, 2, 3, 255];
        change(&mut colors, "windowBg", to);
        assert_eq!((colors["windowBg"], colors["boxBg"]), (to, to));
        assert_eq!(colors["windowFg"], before["windowFg"]);
        // What had another colour already keeps it.
        colors.insert("boxBg".into(), [9; 4]);
        change(&mut colors, "windowBg", [4, 5, 6, 255]);
        assert_eq!(colors["boxBg"], [9; 4]);
    }

    #[test]
    fn names_of_themes_are_known() {
        assert!(is_theme("a.tdesktop-theme") && is_theme("B.TDESKTOP-PALETTE"));
        assert!(!is_theme("a.tdesktop-theme.exe") && !is_theme("tdesktop-theme"));
    }
}
