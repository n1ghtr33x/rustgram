//! Colours, resolved from Telegram Desktop's own palette files.
//!
//! `night.tdesktop-theme` overrides `base.palette`; a value is either a hex
//! colour or the name of another entry, exactly as in Telegram Desktop.
//! `claude.tdesktop-theme` in turn overrides the night theme.

use gpui::{Hsla, rgba};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{LazyLock, RwLock},
};

const BASE: &str = include_str!("../../assets/themes/base.palette");
const NIGHT: &str = include_str!("../../assets/themes/night.tdesktop-theme");
const CLAUDE: &str = include_str!("../../assets/themes/claude.tdesktop-theme");

/// Telegram has a picture behind the chats; this is its colour at night.
const CHAT: &str = "chatBg: #0e1621;";

type Colors = HashMap<String, Hsla>;

/// The looks that the user can choose from
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Theme {
    #[default]
    Claude,
    /// Telegram's own blue night theme
    Night,
}

impl Theme {
    pub const ALL: [Self; 2] = [Self::Claude, Self::Night];

    /// What `layout.txt` calls it
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Night => "night",
        }
    }

    fn colors(self) -> Colors {
        match self {
            Self::Claude => colors(&[BASE, NIGHT, CLAUDE]),
            Self::Night => colors(&[BASE, NIGHT, CHAT]),
        }
    }
}

/// The colours of the chosen theme
static COLORS: LazyLock<RwLock<Colors>> = LazyLock::new(|| RwLock::new(Theme::default().colors()));

/// Everything that is drawn from now on has the colours of this theme.
pub fn set(theme: Theme) {
    *COLORS.write().unwrap() = theme.colors();
}

/// Each theme overrides the ones before it.
fn colors(themes: &[&str]) -> Colors {
    let raw: HashMap<_, _> = themes.iter().flat_map(|theme| parse(theme)).collect();
    raw.keys()
        .filter_map(|k| Some((k.clone(), resolve(&raw, k, 0)?)))
        .collect()
}

fn parse(source: &str) -> HashMap<String, String> {
    source
        .lines()
        .filter_map(|line| {
            let line = line.split("//").next()?.trim();
            let (name, value) = line.strip_suffix(';')?.split_once(':')?;
            let value = value.split('|').next()?.trim();
            Some((name.trim().to_string(), value.to_string()))
        })
        .collect()
}

fn resolve(raw: &HashMap<String, String>, name: &str, depth: usize) -> Option<Hsla> {
    let value = raw.get(name)?;
    match value.strip_prefix('#') {
        Some(hex) => {
            let number = u32::from_str_radix(hex, 16).ok()?;
            Some(rgba(if hex.len() == 6 { number << 8 | 0xff } else { number }).into())
        }
        None if depth < 32 => resolve(raw, value, depth + 1),
        None => None,
    }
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
        let night = Theme::Night.colors();
        assert_eq!(night["chatBg"], rgba(0x0e1621ff).into());
        assert_eq!(night["windowBg"], rgba(0x17212bff).into());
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

    #[test]
    fn every_colour_used_in_the_sources_exists() {
        for theme in Theme::ALL {
            let colors = theme.colors();
            for source in SOURCES.iter() {
                for part in source.split("c(\"").skip(1) {
                    let name = part.split('"').next().unwrap();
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
