//! Colours, resolved from Telegram Desktop's own palette files, and the themes
//! that the user chooses from.
//!
//! A theme overrides `base.palette`; a value is either a hex colour or the name
//! of another entry, exactly as in Telegram Desktop. `claude.tdesktop-theme` in
//! turn overrides the tinted night theme. A theme of Telegram Desktop can take
//! another accent colour: `colorize` reads it anew with that.

use colorize::{Colorizer, Rgba, Scheme, hex, rgb};
use gpui::{Hsla, WindowAppearance, rgba};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
    sync::{
        LazyLock, RwLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

mod colorize;
pub mod editor;
pub mod font;
pub mod own;
mod readable;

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

    /// What is read over the palette
    fn files(self) -> &'static [&'static str] {
        // Telegram has a picture behind the chats, and `chatBg` is its colour:
        // `background.png` of a theme, and for Classic the mean of the four
        // colours of the usual pattern.
        match self {
            Self::Classic => &["chatBg: #a9c595;"],
            Self::Day => &[DAY, "chatBg: #74b4e0;"],
            Self::Tinted => &[TINTED, "chatBg: #0e1621;"],
            Self::Night => &[NIGHT, "chatBg: #18191d;"],
            Self::Claude => &[TINTED, CLAUDE],
        }
    }

    fn colors(self) -> Colors {
        seen(plain(self.files()))
    }

    /// What its colorizer has to know: EmbeddedThemes and ColorizerFrom. Claude
    /// is no theme of Telegram Desktop and has the one accent.
    fn scheme(self) -> Option<Scheme> {
        let (accent, light, keep) = match self {
            Self::Classic | Self::Day => (0x40a7e3, (0, 160), &[][..]),
            Self::Tinted => (0x5288c1, (64, 255), colorize::KEEP_TINTED),
            Self::Night => (0x3fc1b0, (64, 255), colorize::KEEP_NIGHT),
            Self::Claude => return None,
        };
        Some(Scheme { accent, light, keep })
    }

    /// How dark and how light an accent of the theme may be
    pub fn accent_limits(self) -> (i32, i32) {
        self.scheme().map_or((0, 255), |scheme| scheme.light)
    }

    /// The accents that are offered under the tiles: the theme's own and
    /// DefaultAccentColors
    pub fn accents(self) -> Option<[u32; 9]> {
        let own = self.scheme()?.accent;
        let [a, b, c, d, e, f, g, h] = match self {
            Self::Tinted => [0x58bfe8, 0x466f42, 0xaa6084, 0xa46d3c, 0x917bbd, 0xab5149, 0x697b97, 0x9b834b],
            Self::Night => [0x60a8e7, 0x4e9c57, 0xca7896, 0xcc925c, 0xa58ed2, 0xd27570, 0x7b8799, 0xcbac67],
            _ => [0x45bce7, 0x52b440, 0xd46c99, 0xdf8a49, 0x9978c8, 0xc55245, 0x687b98, 0xdea922],
        };
        Some([own, a, b, c, d, e, f, g, h])
    }

    /// The colours with another accent, as ColorizerForTheme, LoadTheme with
    /// it and EnsureAccentReadable leave them
    fn accented(self, accent: u32) -> Option<HashMap<String, Rgba>> {
        let with = Colorizer::new(&self.scheme()?, accent);
        let theme = plain(self.files());
        let mut palette = colorize::load(BASE, &self.files().join("\n"), &with);
        // kMustBeContrast of the style generator
        for (over, under) in [("dialogsMenuIconFg", "dialogsBg"), ("windowBoldFg", "windowBg")] {
            palette.insert(over.into(), colorize::apart(palette[over], palette[under]));
        }
        readable::bubbles(&mut palette, &theme);
        // The picture of a theme follows the accent, the pattern of Classic does not.
        let [r, g, b, a] = theme["chatBg"];
        let [r, g, b] = if self == Self::Classic { [r, g, b] } else { with.plain([r, g, b]) };
        palette.insert("chatBg".into(), [r, g, b, a]);
        Some(palette)
    }
}

/// The accent colour of Windows as it was when it was asked for last, and no
/// colour above white while Windows tells none. Everything is drawn with
/// this one, so that the palette, the tiles and the circles agree.
static SYSTEM_ACCENT: LazyLock<AtomicU32> = LazyLock::new(|| AtomicU32::new(read_system_accent()));

/// The accent colour of Windows, as its window manager keeps it
fn read_system_accent() -> u32 {
    use windows::core::w;
    let found = crate::app::protocol::number(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"));
    // It is kept as opacity, blue, green and red.
    found.map_or(u32::MAX, |color| color.swap_bytes() >> 8)
}

/// SystemAccentColor
pub fn system_accent() -> Option<u32> {
    Some(SYSTEM_ACCENT.load(Ordering::Relaxed)).filter(|color| *color != u32::MAX)
}

/// Asks Windows for its accent colour anew, and tells whether it is another
/// one now: QGuiApplication::paletteChanged. GPUI does not tell of that, so
/// it is asked whenever the window comes to the front.
pub fn note_system_accent() -> bool {
    let now = read_system_accent();
    SYSTEM_ACCENT.swap(now, Ordering::Relaxed) != now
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
    /// The accent colour chosen for each theme of Telegram Desktop, in the
    /// order of `Theme::ALL`: themesAccentColors
    pub accents: [Option<u32>; 4],
    /// The accent colour of Windows goes before them: systemAccentColorEnabled
    pub system_accent: bool,
    /// A theme from a file lies over that of the day and over that of the night
    pub files: [bool; 2],
}

impl Default for Themes {
    /// Whoever had the program before it had this choice keeps the look that it had.
    fn default() -> Self {
        Self { night: Theme::Claude, dark: true, auto: false, ..Self::NEW }
    }
}

impl Themes {
    /// A new installation looks like Telegram Desktop and follows Windows.
    pub const NEW: Self = Self {
        day: Theme::Classic,
        night: Theme::Tinted,
        dark: false,
        auto: true,
        accents: [None; 4],
        system_accent: false,
        files: [false; 2],
    };

    /// The one that is on
    pub fn theme(self) -> Theme {
        if self.dark { self.night } else { self.day }
    }

    /// A theme takes its place in the day or in the night and turns that on.
    pub fn choose(&mut self, theme: Theme) {
        self.dark = theme.is_dark();
        *(if self.dark { &mut self.night } else { &mut self.day }) = theme;
        self.files[self.dark as usize] = false;
    }

    /// Whether the one that is on comes from a file
    pub fn own(self) -> bool {
        self.files[self.dark as usize]
    }

    /// With the automatic night mode, Windows says whether it is night.
    pub fn follow_system(&mut self) {
        if self.auto {
            self.dark = SYSTEM_DARK.load(Ordering::Relaxed);
        }
    }

    /// The accent that a theme has now: that of Windows, or the one chosen
    /// for it. Nothing leaves the theme as its palette is: ColorizerForTheme.
    pub fn accent(self, theme: Theme) -> Option<u32> {
        theme.scheme()?;
        let system = if self.system_accent { system_accent() } else { None };
        system.or(self.accents[theme as usize])
    }

    /// A circle under the tiles: the theme that is on takes this accent, and
    /// Windows decides it no longer.
    pub fn choose_accent(&mut self, accent: u32) {
        let at = self.theme() as usize;
        if let Some(chosen) = self.accents.get_mut(at) {
            (*chosen, self.system_accent) = (Some(accent), false);
        }
    }

    /// What the tile of a theme shows with the accent of the theme:
    /// ColorsFromScheme, and the radio button of CloudListCheck::ensureContrast
    pub fn preview(self, theme: Theme) -> [u32; 4] {
        let colors = theme.preview();
        let with = theme.scheme().zip(self.accent(theme)).map(|(scheme, accent)| Colorizer::new(&scheme, accent));
        let Some(with) = with else { return colors };
        with.tile(colors.map(rgb)).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]))
    }

    /// The lines of `layout.txt` about the accents, and one of them read
    pub fn accent_lines(self) -> String {
        let line = |(theme, accent): (Theme, Option<u32>)| Some(format!("accent_{} = {:06x}\n", theme.name(), accent?));
        Theme::ALL.into_iter().zip(self.accents).filter_map(line).collect()
    }

    pub fn read_accent(&mut self, name: &str, color: &str) {
        let at = Theme::ALL.iter().position(|theme| name.strip_prefix("accent_") == Some(theme.name()));
        // Six hex digits and nothing else: `from_str_radix` would take a sign too.
        let digits = color.len() == 6 && color.bytes().all(|digit| digit.is_ascii_hexdigit());
        let color = u32::from_str_radix(color, 16).ok().filter(|_| digits);
        if let Some(chosen) = at.and_then(|at| self.accents.get_mut(at)) {
            *chosen = color;
        }
    }

    fn colors(self) -> Colors {
        if let Some(own) = own::colors(self) {
            return seen(own);
        }
        let theme = self.theme();
        self.accent(theme).and_then(|accent| theme.accented(accent)).map_or_else(|| theme.colors(), seen)
    }
}

/// The colours of the chosen theme
static COLORS: LazyLock<RwLock<Colors>> =
    LazyLock::new(|| RwLock::new(Themes::default().theme().colors()));

/// What the settings said the last time
static SET: RwLock<Themes> = RwLock::new(Themes::NEW);

/// Everything that is drawn from now on has the colours of the theme that is
/// on, with its accent.
pub fn set(themes: Themes) {
    *SET.write().unwrap() = themes;
    *COLORS.write().unwrap() = themes.colors();
}

/// The same after a theme was tried on or taken off, in every window
pub fn again(cx: &mut gpui::App) {
    let themes = *SET.read().unwrap();
    set(themes);
    cx.refresh_windows();
}

/// The colours as GPUI draws them
fn seen(palette: HashMap<String, Rgba>) -> Colors {
    palette.into_iter().map(|(name, color)| (name, rgba(u32::from_be_bytes(color)).into())).collect()
}

/// The palette with a theme on top of it. Each part of a theme overrides the ones before it.
fn plain(theme: &[&str]) -> HashMap<String, Rgba> {
    let base = parse(BASE);
    let theme: Raw = theme.iter().flat_map(|part| parse(part)).collect();
    let names = base.keys().chain(theme.keys());
    names.filter_map(|name| Some((name.clone(), resolve(&base, &theme, name, 0)?.0))).collect()
}

/// The lines `name: value;` of a palette file, in their order
fn lines(source: &str) -> impl Iterator<Item = (&str, &str)> {
    source.lines().filter_map(|line| {
        let line = line.split("//").next()?.trim();
        let (name, value) = line.strip_suffix(';')?.split_once(':')?;
        Some((name.trim(), value.trim()))
    })
}

fn parse(source: &str) -> Raw {
    lines(source).map(|(name, value)| (name.to_string(), value.to_string())).collect()
}

/// The colour of a name, and whether the theme is what says it. An entry that a
/// theme leaves out takes the colour after `|` in the palette, but only if the
/// theme says that one: `palette::compute` of Telegram Desktop.
fn resolve(base: &Raw, theme: &Raw, name: &str, depth: usize) -> Option<(Rgba, bool)> {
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

thread_local! {
    /// The colours of `under`, while something is drawn with them, and the
    /// last ones that were made for it
    static UNDER: RefCell<Option<Rc<Colors>>> = const { RefCell::new(None) };
    static MADE: RefCell<Option<(Themes, Rc<Colors>)>> = const { RefCell::new(None) };
}

/// Draws with the colours of the day or of the night, whichever is on:
/// ChatStyle::applyCustomPalette. Only what asks for its colours at once has them.
pub fn under<T>(dark: bool, draw: impl FnOnce() -> T) -> T {
    let set = *SET.read().unwrap();
    if dark == set.dark {
        return draw();
    }
    let themes = Themes { dark, ..set };
    let colors = MADE.with_borrow_mut(|made| match made {
        Some((of, colors)) if *of == themes => colors.clone(),
        _ => made.insert((themes, Rc::new(themes.colors()))).1.clone(),
    });
    /// Takes the colours off again, whatever happens while they are on.
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            UNDER.set(None);
        }
    }
    let _off = Off;
    UNDER.set(Some(colors));
    draw()
}

/// Looks a colour up by its Telegram Desktop name.
pub fn c(name: &str) -> Hsla {
    if let Some(color) = UNDER.with_borrow(|under| under.as_ref()?.get(name).copied()) {
        return color;
    }
    // Nothing writes while the theme stays, so this lock costs next to nothing.
    let color = COLORS.read().unwrap().get(name).copied();
    color.unwrap_or_else(|| panic!("unknown palette colour {name}"))
}

/// Telegram's mapping from a peer id to one of its eight palette entries.
pub fn peer_index(id: i64) -> usize {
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

/// People who have deleted their accounts, and the chats with them. None of
/// them comes back.
static GONE: RwLock<BTreeSet<i64>> = RwLock::new(BTreeSet::new());

pub fn note_gone(id: i64) {
    GONE.write().unwrap().insert(id);
}

pub fn is_gone(id: i64) -> bool {
    GONE.read().unwrap().contains(&id)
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

/// The first colour of those beyond the theme, for the day and for the night
static EXACT: RwLock<BTreeMap<i32, [Hsla; 2]>> = RwLock::new(BTreeMap::new());

pub fn learn_exact(colors: impl Iterator<Item = (i32, [Hsla; 2])>) {
    *EXACT.write().unwrap() = colors.collect();
}

/// Whether the theme is one of the night. A test holds `Theme::is_dark` to this.
pub fn night() -> bool {
    c("windowBg").l < 0.5
}

pub fn peer_name(id: i64) -> Hsla {
    let color = PAINTED.read().unwrap().get(&id).copied();
    color.map_or_else(|| c(&format!("historyPeer{}NameFg", peer_index(id))), accent_fg)
}

/// The colour that Telegram calls by this number
pub fn accent_fg(color: i32) -> Hsla {
    if let Some(sides) = EXACT.read().unwrap().get(&color) {
        return sides[night() as usize];
    }
    let known = BEYOND.read().unwrap().get(&color).copied().unwrap_or(color);
    accent_name(known.rem_euclid(ACCENTS as i32) as usize)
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

    /// Every string in the sources that names a colour, however it is passed
    /// on. What only the tests of a file name is not drawn.
    fn used(colors: &Colors) -> Vec<&'static str> {
        let drawn = |source: &'static String| source.split("mod tests {").next().unwrap_or_default();
        SOURCES.iter().map(drawn).flat_map(|s| s.split('"')).filter(|s| colors.contains_key(*s)).collect()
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

    /// What is read, and what is glanced at
    const READ: [(&str, &str); 10] = [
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
    const GLANCED: [(&str, &str); 24] = [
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

    /// What Telegram Desktop's own themes are held to: what is read has the
    /// contrast of WCAG, and what is glanced at stands out at least. Their
    /// white on blue and grey on white are below 4.5 by design.
    #[test]
    fn telegram_themes_are_readable() {
        for theme in [Theme::Classic, Theme::Day, Theme::Tinted, Theme::Night] {
            let colors = theme.colors();
            let pairs = READ.iter().map(|pair| (pair, 4.5)).chain(GLANCED.iter().map(|pair| (pair, 2.)));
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

    /// What Telegram Desktop makes of its themes with other accents. Its own
    /// code (style_palette_colorizer.cpp, LoadTheme, palette::finalize and
    /// EnsureBubblesReadable) was run with the QColor of Qt 6.11 for these.
    #[test]
    fn a_theme_takes_another_accent() {
        for (theme, accent, name, wanted) in [
            (Theme::Classic, 0xd46c99, "windowBgActive", 0xd46c99ff_u32),
            (Theme::Classic, 0xd46c99, "windowActiveTextFg", 0xbf4b7fff),
            (Theme::Classic, 0xd46c99, "dialogsBgActive", 0xca6993ff),
            (Theme::Classic, 0xd46c99, "msgInBgSelected", 0xebccd7ff),
            (Theme::Classic, 0xd46c99, "sideBarBgActive", 0x281b1fff),
            // What is not near the old accent stays, and so do the names of people.
            (Theme::Classic, 0xd46c99, "msgOutBg", 0xeffddeff),
            (Theme::Classic, 0xd46c99, "historyPeer1NameFg", 0xc03d33ff),
            (Theme::Tinted, 0xa46d3c, "boxTextFgGood", 0x5598dbff),
            // A name that the theme leaves out takes what stands after `|` in the palette.
            (Theme::Classic, 0xd46c99, "dialogsArchiveFg", 0x222222ff),
            (Theme::Classic, 0x40a7e3, "windowActiveTextFg", 0x168dcdff),
            // The pattern behind the chats of Classic stays, the picture of another theme does not.
            (Theme::Classic, 0xd46c99, "chatBg", 0xa9c595ff),
            (Theme::Day, 0x52b440, "chatBg", 0x6fb165ff),
            (Theme::Day, 0x52b440, "windowBgActive", 0x54b440ff),
            (Theme::Day, 0x52b440, "msgOutBg", 0xe3f9dfff),
            (Theme::Tinted, 0xa46d3c, "windowBg", 0x241a12ff),
            (Theme::Tinted, 0xa46d3c, "windowBgActive", 0xa46c3cff),
            (Theme::Tinted, 0xa46d3c, "msgOutBg", 0x653f1fff),
            (Theme::Tinted, 0xa46d3c, "historyLinkOutFg", 0xffab77ff),
            (Theme::Tinted, 0xa46d3c, "chatBg", 0x1c140aff),
            (Theme::Night, 0x60a8e7, "dialogsBgActive", 0x1966b3ff),
            (Theme::Night, 0x60a8e7, "lightButtonFg", 0x91c7f6ff),
            (Theme::Night, 0x60a8e7, "windowBg", 0x282e33ff),
            (Theme::Night, 0x60a8e7, "chatBg", 0x18191dff),
            // lightnessMax and lightnessMin
            (Theme::Classic, 0xffffff, "windowBgActive", 0xa0a0a0ff),
            (Theme::Tinted, 0x000000, "windowBgActive", 0x404040ff),
            // keepContrast: white on a button that has become light turns dark.
            (Theme::Tinted, 0xffffff, "activeButtonFg", 0x383838ff),
            (Theme::Night, 0xffffff, "activeButtonFg", 0x282e33ff),
            (Theme::Night, 0x60a8e7, "activeButtonFg", 0xffffffff),
            // EnsureBubblesReadable: the colorizer alone gives bd8213, 3f9924, bdeafc and 383838.
            (Theme::Tinted, 0xdea922, "msgOutBgSelected", 0x6c4800ff),
            (Theme::Tinted, 0xdea922, "msgInBgSelected", 0xa06c00ff),
            (Theme::Tinted, 0x52b440, "msgInBgSelected", 0x2c8806ff),
            (Theme::Classic, 0x52b440, "historyLinkInFgSelected", 0x2b970bff),
            (Theme::Day, 0x45bce7, "msgOutBgSelected", 0xbae7f9ff),
            (Theme::Day, 0x45bce7, "historyFileOutIconFgSelected", 0xbae7f9ff),
            (Theme::Night, 0x000000, "msgInMonoFg", 0x828282ff),
        ] {
            let got = u32::from_be_bytes(theme.accented(accent).unwrap()[name]);
            assert_eq!(got, wanted, "{name} of {theme:?} with {accent:06x}: {got:08x}");
        }
        assert!(Theme::Claude.accented(0xd46c99).is_none());
        // The tiles: the background, both messages and the radio button
        for (theme, accent, wanted) in [
            (Theme::Classic, 0xd46c99, [0x9bd494, 0xeaffdc, 0xffffff, 0xffffff]),
            (Theme::Day, 0x52b440, [0x83c674, 0xe2ffdc, 0xffffff, 0xffffff]),
            (Theme::Tinted, 0xa46d3c, [0x52433b, 0xbf7049, 0x776258, 0xbf7049]),
            (Theme::Night, 0x60a8e7, [0x485761, 0x6b808d, 0x6b808d, 0x98c2e4]),
            // Its radio button would be lost on the background.
            (Theme::Night, 0x123456, [0x485761, 0x6b808d, 0x6b808d, 0x0b1015]),
        ] {
            let mut themes = Themes::NEW;
            assert_eq!(themes.preview(theme), theme.preview());
            themes.accents[theme as usize] = Some(accent);
            assert_eq!(themes.preview(theme), wanted, "{theme:?} with {accent:06x}");
        }
    }

    #[test]
    fn an_accent_is_chosen_for_the_theme_that_is_on() {
        let mut themes = Themes { system_accent: true, ..Themes::NEW };
        themes.choose_accent(0xd46c99);
        themes.choose(Theme::Night);
        themes.choose_accent(0x60a8e7);
        assert_eq!((themes.accents, themes.system_accent), ([Some(0xd46c99), None, None, Some(0x60a8e7)], false));
        assert_eq!(themes.accent(Theme::Classic), Some(0xd46c99));
        assert_eq!((themes.accent(Theme::Day), themes.accent(Theme::Claude)), (None, None));
        // Claude has no other accents.
        themes.choose(Theme::Claude);
        themes.choose_accent(0x123456);
        assert_eq!(themes.accents, [Some(0xd46c99), None, None, Some(0x60a8e7)]);
        assert_eq!((Theme::Claude.accents(), Theme::Claude.accent_limits()), (None, (0, 255)));
        assert_eq!(Theme::Tinted.accents().unwrap()[..2], [0x5288c1, 0x58bfe8]);
        // As `layout.txt` keeps them
        assert_eq!(themes.accent_lines(), "accent_classic = d46c99\naccent_night = 60a8e7\n");
        let mut read = Themes::NEW;
        for (name, color) in [("accent_classic", "d46c99"), ("accent_night", "60a8e7"), ("accent_claude", "123456")] {
            read.read_accent(name, color);
        }
        assert_eq!(read.accents, themes.accents);
        read.read_accent("accent_night", "1234567");
        read.read_accent("accent_classic", "pink");
        assert_eq!(read.accents, [None; 4]);
        for (wrong, right) in [("fff", None), ("+d46c9", None), ("d46c99 ", None), ("D46C99", Some(0xd46c99))] {
            read.read_accent("accent_day", wrong);
            assert_eq!(read.accents[1], right, "{wrong}");
        }
    }

    /// With every accent what is read keeps the contrast of WCAG, and in a
    /// message every part keeps the floor that EnsureBubblesReadable has for
    /// it, unless the theme itself is below that. With the accents that are
    /// offered under the tiles the rest stands out as before.
    #[test]
    fn every_accent_leaves_the_text_readable() {
        let selected = [("historyTextInFgSelected", "msgInBgSelected"), ("historyTextOutFgSelected", "msgOutBgSelected")];
        // The link, the service text, the date, the monospace text; and the
        // floors of GlobalFloors by day and by night.
        let roles = [("historyLink{}Fg", 2.5_f32, 3.), ("msg{}ServiceFg", 2.2, 3.), ("msg{}DateFg", 1.7, 3.), ("msg{}MonoFg", 2.4, 3.)];
        for theme in [Theme::Classic, Theme::Day, Theme::Tinted, Theme::Night] {
            let plain = theme.colors();
            let offered = theme.accents().unwrap();
            for accent in offered.into_iter().chain([0x000000, 0xffffff, 0xff0000, 0x00ff00, 0xffff00, 0x0078d4]) {
                let colors = seen(theme.accented(accent).unwrap());
                let told = |text: &str, back: &str, least: f32| {
                    let ratio = contrast(&colors, text, back);
                    assert!(ratio >= least, "{text} on {back} in {theme:?} with {accent:06x}: {ratio}");
                };
                READ.iter().chain(&selected).for_each(|(text, back)| told(text, back, 4.5));
                for (way, bubble) in [("In", "msgInBg"), ("Out", "msgOutBg")] {
                    for (role, day, night) in roles {
                        let role = role.replace("{}", way);
                        let floor = if theme.is_dark() { night } else { day };
                        // The contrast is counted a little differently there.
                        told(&role, bubble, floor.min(contrast(&plain, &role, bubble)) - 0.02);
                    }
                }
                if offered.contains(&accent) {
                    GLANCED.iter().for_each(|(text, back)| told(text, back, 1.9));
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
