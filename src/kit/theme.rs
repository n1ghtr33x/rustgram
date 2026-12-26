//! Colours, resolved from Telegram Desktop's own palette files, and the themes
//! that the user chooses from.
//!
//! A theme overrides `base.palette`; a value is either a hex colour or the name
//! of another entry, exactly as in Telegram Desktop. `claude.tdesktop-theme` in
//! turn overrides the tinted night theme.

use gpui::{Hsla, WindowAppearance, rgba};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        LazyLock, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// `colors.palette` and the palettes inside `day-blue`, `night` and `night-green.tdesktop-theme`
const BASE: &str = include_str!("../../assets/themes/base.palette");
const DAY: &str = include_str!("../../assets/themes/day-blue.tdesktop-theme");
const TINTED: &str = include_str!("../../assets/themes/night.tdesktop-theme");
const NIGHT: &str = include_str!("../../assets/themes/night-green.tdesktop-theme");
const CLAUDE: &str = include_str!("../../assets/themes/claude.tdesktop-theme");

type Colors = HashMap<String, Hsla>;
type Raw = HashMap<String, String>;

/// The looks that the user can choose from: the four of Telegram Desktop and one more
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Theme {
    Classic,
    Day,
    Tinted,
    Night,
    Claude,
}

impl Theme {
    pub const ALL: [Self; 5] = [Self::Classic, Self::Day, Self::Tinted, Self::Night, Self::Claude];

    /// What `layout.txt` calls it
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Day => "day",
            Self::Tinted => "tinted",
            Self::Night => "night",
            Self::Claude => "claude",
        }
    }

    /// Whether it is a theme for the night
    pub fn is_dark(self) -> bool {
        !matches!(self, Self::Classic | Self::Day)
    }

    /// What its tile in the settings shows: the background, a sent message, a
    /// received one and the radio button. These are `EmbeddedThemes` of Telegram
    /// Desktop with their radiobuttonActive, which its `EnsureContrast` leaves
    /// as it is on these backgrounds.
    pub fn preview(self) -> [u32; 4] {
        match self {
            Self::Classic => [0x9bd494, 0xeaffdc, 0xffffff, 0xffffff],
            Self::Day => [0x7ec4ea, 0xd7f0ff, 0xffffff, 0xffffff],
            Self::Tinted => [0x485761, 0x5ca7d4, 0x6b808d, 0x5ca7d4],
            Self::Night => [0x485761, 0x6b808d, 0x6b808d, 0x75bfb5],
            Self::Claude => [0x262624, 0x141413, 0x353532, 0xd97757],
        }
    }

    fn colors(self) -> Colors {
        // Telegram has a picture behind the chats, and `chatBg` is its colour:
        // `background.png` of a theme, and for Classic the mean of the four
        // colours of the usual pattern.
        match self {
            Self::Classic => colors(&["chatBg: #a9c595;"]),
            Self::Day => colors(&[DAY, "chatBg: #74b4e0;"]),
            Self::Tinted => colors(&[TINTED, "chatBg: #0e1621;"]),
            Self::Night => colors(&[NIGHT, "chatBg: #18191d;"]),
            Self::Claude => colors(&[TINTED, CLAUDE]),
        }
    }
}

/// Whether Windows is dark. `main` says it at the start and after every change.
static SYSTEM_DARK: AtomicBool = AtomicBool::new(false);

pub fn note_system(appearance: WindowAppearance) {
    let dark = matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark);
    SYSTEM_DARK.store(dark, Ordering::Relaxed);
}

/// What the user has chosen, as Telegram Desktop keeps it: a theme for the day,
/// one for the night, which of the two is on, and whether Windows decides that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Themes {
    pub day: Theme,
    pub night: Theme,
    pub dark: bool,
    pub auto: bool,
}

impl Default for Themes {
    /// Whoever had the program before it had this choice keeps the look that it had.
    fn default() -> Self {
        Self { day: Theme::Classic, night: Theme::Claude, dark: true, auto: false }
    }
}

impl Themes {
    /// A new installation looks like Telegram Desktop and follows Windows.
    pub const NEW: Self =
        Self { day: Theme::Classic, night: Theme::Tinted, dark: false, auto: true };

    /// The one that is on
    pub fn theme(self) -> Theme {
        if self.dark { self.night } else { self.day }
    }

    /// A theme takes its place in the day or in the night and turns that on.
    pub fn choose(&mut self, theme: Theme) {
        self.dark = theme.is_dark();
        *(if self.dark { &mut self.night } else { &mut self.day }) = theme;
    }

    /// With the automatic night mode, Windows says whether it is night.
    pub fn follow_system(&mut self) {
        if self.auto {
            self.dark = SYSTEM_DARK.load(Ordering::Relaxed);
        }
    }
}

/// The colours of the chosen theme
static COLORS: LazyLock<RwLock<Colors>> =
    LazyLock::new(|| RwLock::new(Themes::default().theme().colors()));

/// Everything that is drawn from now on has the colours of this theme.
pub fn set(theme: Theme) {
    *COLORS.write().unwrap() = theme.colors();
}

/// The palette with a theme on top of it. Each part of a theme overrides the ones before it.
fn colors(theme: &[&str]) -> Colors {
    let base = parse(BASE);
    let theme: Raw = theme.iter().flat_map(|part| parse(part)).collect();
    let names = base.keys().chain(theme.keys());
    names.filter_map(|name| Some((name.clone(), resolve(&base, &theme, name, 0)?.0))).collect()
}

fn parse(source: &str) -> Raw {
    source
        .lines()
        .filter_map(|line| {
            let line = line.split("//").next()?.trim();
            let (name, value) = line.strip_suffix(';')?.split_once(':')?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect()
}

fn hex(value: &str) -> Option<Hsla> {
    let hex = value.strip_prefix('#')?;
    let number = u32::from_str_radix(hex, 16).ok()?;
    Some(rgba(if hex.len() == 6 { number << 8 | 0xff } else { number }).into())
}

/// The colour of a name, and whether the theme is what says it. An entry that a
/// theme leaves out takes the colour after `|` in the palette, but only if the
/// theme says that one: `palette::compute` of Telegram Desktop.
fn resolve(base: &Raw, theme: &Raw, name: &str, depth: usize) -> Option<(Hsla, bool)> {
    if depth > 32 {
        return None;
    }
    let next = |name: &str| resolve(base, theme, name, depth + 1);
    if let Some(value) = theme.get(name) {
        return Some((hex(value).or_else(|| Some(next(value)?.0))?, true));
    }
    let value = base.get(name)?;
    let (value, instead) = value.split_once('|').map_or((value.as_str(), None), |(value, instead)| {
        (value.trim(), Some(instead.trim()))
    });
    if let Some(said) = instead.and_then(next).filter(|(_, said)| *said) {
        return Some(said);
    }
    hex(value).map(|color| (color, false)).or_else(|| next(value))
}

/// Looks a colour up by its Telegram Desktop name.
pub fn c(name: &str) -> Hsla {
    // Nothing writes while the theme stays, so this lock costs next to nothing.
    let color = COLORS.read().unwrap().get(name).copied();
    color.unwrap_or_else(|| panic!("unknown palette colour {name}"))
}

/// Telegram's mapping from a peer id to one of its eight palette entries.
fn peer_index(id: i64) -> usize {
    entry(accent(id))
}

const MAP: [usize; ACCENTS] = [0, 7, 4, 1, 6, 3, 5];

fn entry(accent: usize) -> usize {
    MAP[accent % ACCENTS] + 1
}

/// The colours that people and chats can have. All others are made of these.
pub const ACCENTS: usize = 7;

/// What Telegram has said about colours: those of people and chats that differ
/// from the usual one, and what stands for the colours beyond the first ones
static PAINTED: RwLock<BTreeMap<i64, i32>> = RwLock::new(BTreeMap::new());
static BEYOND: RwLock<BTreeMap<i32, i32>> = RwLock::new(BTreeMap::new());

fn usual(id: i64) -> usize {
    (id.unsigned_abs() % ACCENTS as u64) as usize
}

pub fn accent(id: i64) -> usize {
    let painted = PAINTED.read().unwrap().get(&id).copied();
    let Some(color) = painted else { return usual(id) };
    let known = BEYOND.read().unwrap().get(&color).copied().unwrap_or(color);
    known.rem_euclid(ACCENTS as i32) as usize
}

pub fn paint(id: i64, color: i32) {
    let mut painted = PAINTED.write().unwrap();
    if color == usual(id) as i32 {
        painted.remove(&id);
    } else {
        painted.insert(id, color);
    }
}

pub fn learn_accents(colors: impl Iterator<Item = (i32, i32)>) {
    *BEYOND.write().unwrap() = colors.collect();
}

pub fn accent_name(accent: usize) -> Hsla {
    c(&format!("historyPeer{}NameFg", entry(accent)))
}

pub fn userpic(id: i64) -> (Hsla, Hsla) {
    let i = peer_index(id);
    (
        c(&format!("historyPeer{i}UserpicBg")),
        c(&format!("historyPeer{i}UserpicBg2")),
    )
}

pub fn peer_name(id: i64) -> Hsla {
    c(&format!("historyPeer{}NameFg", peer_index(id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_have_their_own_colours() {
        let id = 7_000_000_003;
        let usual = accent(id);
        paint(id, usual as i32 + 1);
        assert_eq!(accent(id), usual + 1);
        paint(id, usual as i32);
        assert_eq!(accent(id), usual);
        assert!(!PAINTED.read().unwrap().contains_key(&id));
        // A colour beyond the first ones stands for one of them.
        learn_accents([(12, 4)].into_iter());
        paint(id, 12);
        assert_eq!(accent(id), 4);
        paint(id, 9);
        assert_eq!(accent(id), 2);
    }

    #[test]
    fn themes_override_each_other_and_references_resolve() {
        // Other tests read the chosen theme at the same time, so none of them sets it.
        let claude = Theme::Claude.colors();
        assert_eq!(claude["windowBg"], rgba(0x262624ff).into());
        assert_eq!(claude["msgOutBg"], rgba(0x141413ff).into());
        // Only in the night theme, and a reference in the base palette
        assert_eq!(claude["titleButtonCloseBgActiveOver"], rgba(0xe92539ff).into());
        assert_eq!(claude["mediaviewVideoBg"], rgba(0x000000ff).into());
        let tinted = Theme::Tinted.colors();
        assert_eq!(tinted["chatBg"], rgba(0x0e1621ff).into());
        assert_eq!(tinted["windowBg"], rgba(0x17212bff).into());
        assert_eq!(Theme::Night.colors()["windowBg"], rgba(0x282e33ff).into());
        assert_eq!(Theme::Day.colors()["msgOutBg"], rgba(0xdef1fdff).into());
        let classic = Theme::Classic.colors();
        assert_eq!(classic["windowBg"], rgba(0xffffffff).into());
        // `#525252 | dialogsNameFg` in the palette: a theme that says the name says this too.
        assert_eq!(classic["dialogsArchiveFg"], rgba(0x525252ff).into());
        assert_eq!(tinted["dialogsArchiveFg"], tinted["dialogsNameFg"]);
    }

    #[test]
    fn a_theme_belongs_to_the_day_or_to_the_night() {
        let mut themes = Themes::NEW;
        assert_eq!(themes.theme(), Theme::Classic);
        themes.choose(Theme::Night);
        assert_eq!((themes.theme(), themes.day, themes.dark), (Theme::Night, Theme::Classic, true));
        themes.choose(Theme::Day);
        assert_eq!((themes.theme(), themes.night), (Theme::Day, Theme::Night));
        // Windows decides only in the automatic night mode. No other test asks it.
        note_system(WindowAppearance::Dark);
        themes.follow_system();
        assert_eq!(themes.theme(), Theme::Night);
        note_system(WindowAppearance::Light);
        themes.follow_system();
        assert_eq!(themes.theme(), Theme::Day);
        themes.auto = false;
        note_system(WindowAppearance::Dark);
        themes.follow_system();
        assert_eq!(themes.theme(), Theme::Day);
        assert_eq!(Themes::default().theme(), Theme::Claude);
        for theme in Theme::ALL {
            assert_eq!(theme.is_dark(), theme.colors()["windowBg"].l < 0.5, "{theme:?}");
        }
    }

    /// Everything in `src`
    static SOURCES: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
        crate::app::hidden::sources().into_iter().map(|(_, text)| text).collect()
    });

    /// Every string in the sources that names a colour, however it is passed on.
    fn used(colors: &Colors) -> Vec<&'static str> {
        SOURCES.iter().flat_map(|s| s.split('"')).filter(|s| colors.contains_key(*s)).collect()
    }

    #[test]
    fn nothing_blue_is_left() {
        let claude = Theme::Claude.colors();
        let mut left = Vec::new();
        // The lines of charts are told apart by all colours.
        for name in used(&claude).into_iter().filter(|name| !name.starts_with("statisticsChartLine")) {
            for name in [name.to_string(), format!("{name}Active")] {
                let Some(color) = claude.get(&name) else { continue };
                let blue = (0.45..0.72).contains(&color.h) && color.s > 0.12 && color.l > 0.03;
                if blue && color.l <= 0.97 {
                    left.push(name);
                }
            }
        }
        assert!(left.is_empty(), "{left:?}");
    }

    /// The contrast of WCAG; 4.5 is enough for small text.
    fn contrast(colors: &Colors, a: &str, b: &str) -> f32 {
        let light = |name: &str| {
            let color = gpui::Rgba::from(colors[name]);
            let part = |v: f32| {
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b) + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_is_readable() {
        let claude = Theme::Claude.colors();
        for (text, back) in [
            ("windowFg", "windowBg"),
            ("windowSubTextFg", "windowBg"),
            ("windowSubTextFg", "boxBg"),
            ("windowActiveTextFg", "windowBg"),
            ("lightButtonFg", "boxBg"),
            ("attentionButtonFg", "boxBg"),
            ("placeholderFg", "historyComposeAreaBg"),
            ("dialogsTextFg", "dialogsBg"),
            ("dialogsTextFgActive", "dialogsBgActive"),
            ("dialogsTextFgServiceActive", "dialogsBgActive"),
            ("sideBarTextFg", "sideBarBg"),
            ("sideBarTextFgActive", "sideBarBgActive"),
            ("historyTextInFg", "msgInBg"),
            ("msgInDateFg", "msgInBg"),
            ("msgOutDateFg", "msgOutBg"),
            ("msgOutServiceFg", "msgOutBg"),
            ("historyLinkInFg", "msgInBg"),
            ("historyLinkOutFg", "msgOutBg"),
            ("msgInMonoFg", "msgInBg"),
            ("msgOutMonoFg", "msgOutBg"),
            ("botKbColor", "botKbBg"),
        ] {
            let ratio = contrast(&claude, text, back);
            assert!(ratio >= 4.5, "{text} on {back}: {ratio}");
        }
        for i in 1..=8 {
            let ratio = contrast(&claude, &format!("historyPeer{i}NameFg"), "msgInBg");
            assert!(ratio >= 4.5, "name {i}: {ratio}");
        }
    }

    /// What Telegram Desktop's own themes are held to: what is read has the
    /// contrast of WCAG, and what is glanced at stands out at least. Their
    /// white on blue and grey on white are below 4.5 by design.
    #[test]
    fn telegram_themes_are_readable() {
        let read = [
            ("windowFg", "windowBg"),
            ("windowBoldFg", "windowBg"),
            ("boxTextFg", "boxBg"),
            ("boxTitleFg", "boxBg"),
            ("historyComposeAreaFg", "historyComposeAreaBg"),
            ("dialogsNameFg", "dialogsBg"),
            ("historyTextInFg", "msgInBg"),
            ("historyTextOutFg", "msgOutBg"),
            ("botKbColor", "botKbBg"),
            ("toastFg", "toastBg"),
        ];
        let glanced = [
            ("windowSubTextFg", "windowBg"),
            ("windowActiveTextFg", "windowBg"),
            ("menuIconFg", "windowBg"),
            ("lightButtonFg", "boxBg"),
            ("attentionButtonFg", "boxBg"),
            ("activeButtonFg", "activeButtonBg"),
            ("placeholderFg", "historyComposeAreaBg"),
            ("dialogsTextFg", "dialogsBg"),
            ("dialogsDateFg", "dialogsBg"),
            ("dialogsNameFgActive", "dialogsBgActive"),
            ("dialogsTextFgActive", "dialogsBgActive"),
            ("dialogsUnreadFg", "dialogsUnreadBg"),
            ("sideBarTextFg", "sideBarBg"),
            ("sideBarIconFg", "sideBarBg"),
            ("sideBarTextFgActive", "sideBarBgActive"),
            ("msgInDateFg", "msgInBg"),
            ("msgOutDateFg", "msgOutBg"),
            ("msgOutServiceFg", "msgOutBg"),
            ("historyLinkInFg", "msgInBg"),
            ("historyLinkOutFg", "msgOutBg"),
            ("msgInMonoFg", "msgInBg"),
            ("msgOutMonoFg", "msgOutBg"),
            ("historyOutIconFg", "msgOutBg"),
            ("emojiIconFg", "emojiPanBg"),
        ];
        for theme in [Theme::Classic, Theme::Day, Theme::Tinted, Theme::Night] {
            let colors = theme.colors();
            let pairs = read.iter().map(|pair| (pair, 4.5)).chain(glanced.iter().map(|pair| (pair, 2.)));
            for ((text, back), least) in pairs {
                let ratio = contrast(&colors, text, back);
                assert!(ratio >= least, "{text} on {back} in {theme:?}: {ratio}");
            }
            for i in 1..=8 {
                let ratio = contrast(&colors, &format!("historyPeer{i}NameFg"), "msgInBg");
                assert!(ratio >= 2., "name {i} in {theme:?}: {ratio}");
            }
            // Bubbles are told from what is behind them.
            assert!(contrast(&colors, "msgInBg", "chatBg") > 1.1, "{theme:?}");
        }
    }

    #[test]
    fn every_colour_used_in_the_sources_exists() {
        let themes = Theme::ALL.map(|theme| (theme, theme.colors()));
        let known = |word: &&str| themes.iter().any(|(_, colors)| colors.contains_key(*word));
        for source in SOURCES.iter() {
            // What `c` is asked for, and every string that some theme has a colour
            // for: most names pass through variables and tables.
            let asked = source.split("c(\"").skip(1).map(|part| part.split('"').next().unwrap());
            for name in asked.chain(source.split('"').filter(known)) {
                for (theme, colors) in &themes {
                    assert!(colors.contains_key(name), "{name} in {theme:?}");
                }
            }
        }
    }

    #[test]
    fn every_peer_has_colours() {
        for id in -20..20 {
            userpic(id);
            peer_name(id);
        }
    }
}
