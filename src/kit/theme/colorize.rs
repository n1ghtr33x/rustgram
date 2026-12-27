//! Another accent colour for a theme: the colorizer of Telegram Desktop
//! (style_palette_colorizer.cpp, window_themes_embedded.cpp), with the numbers
//! of QColor, so that every colour comes out as it does there.

use std::collections::HashMap;

/// Red, green, blue and opacity
pub type Rgba = [u8; 4];
/// What QColor::getHsv and getHsl give: the hue in degrees, or -1 for a grey,
/// and two parts of 0 to 255
pub type Triple = [i32; 3];

/// QColor keeps every part in 16 bits.
const WHOLE: f32 = 65535.;
/// kEnoughLightnessForContrast
const APART: i32 = 64;
/// hueThreshold of ColorizerFrom: colours this close to the accent follow it
const NEAR: i32 = 15;

pub fn rgb(color: u32) -> [u8; 3] {
    [(color >> 16) as u8, (color >> 8) as u8, color as u8]
}

fn wide(color: [u8; 3]) -> [u16; 3] {
    color.map(|part| part as u16 * 0x101)
}

/// qt_div_257: a part of QColor as one of 255
fn short(part: i32) -> i32 {
    let part = part + 0x80;
    (part - (part >> 8)) >> 8
}

fn narrow(color: [u16; 3]) -> [u8; 3] {
    color.map(|part| short(part as i32) as u8)
}

/// qRound of what is never below zero
fn round(part: f32) -> i32 {
    (part + 0.5) as i32
}

/// The parts of a colour, the largest of them and the smallest. Qt 6.11
/// gives what comes of counting with the whole parts, not with fractions.
fn parts(color: [u16; 3]) -> ([f32; 3], f32, f32) {
    let [r, g, b] = color.map(f32::from);
    ([r, g, b], r.max(g).max(b), r.min(g).min(b))
}

/// The hue of a colour that is no grey, as toHsv and toHsl find it: a sixth
/// of the circle at a time, and kept in hundredths of a degree
fn hue([r, g, b]: [f32; 3], max: f32, delta: f32) -> i32 {
    let sixth = if r == max {
        (g - b) / delta
    } else if g == max {
        2. + (b - r) / delta
    } else {
        4. + (r - g) / delta
    };
    round((if sixth < 0. { sixth + 6. } else { sixth }) * 6000.) / 100
}

/// QColor::toHsv and getHsv
fn to_hsv(color: [u16; 3]) -> Triple {
    let (color, max, min) = parts(color);
    let delta = max - min;
    let value = short(max as i32);
    if delta == 0. {
        return [-1, 0, value];
    }
    [hue(color, max, delta), short(round(delta / max * WHOLE)), value]
}

/// QColor::fromHsv and toRgb
fn from_hsv([hue, saturation, value]: Triple) -> [u16; 3] {
    let (saturation, value) = (saturation as u16 * 0x101, value as u16 * 0x101);
    if saturation == 0 || hue == -1 {
        return [value; 3];
    }
    let h = (hue % 360 * 100) as f32 / 6000.;
    let (s, v) = (saturation as f32 / WHOLE, value as f32 / WHOLE);
    let i = h as i32;
    let f = h - i as f32;
    let p = v * (1. - s);
    let color = if i & 1 == 1 {
        let q = v * (1. - s * f);
        match i {
            1 => [q, v, p],
            3 => [p, q, v],
            _ => [v, p, q],
        }
    } else {
        let t = v * (1. - s * (1. - f));
        match i {
            0 => [v, t, p],
            2 => [p, v, t],
            _ => [t, p, v],
        }
    };
    color.map(|part| round(part * WHOLE) as u16)
}

/// QColor::toHsl and getHsl
fn to_hsl(color: [u16; 3]) -> Triple {
    let (color, max, min) = parts(color);
    let (delta, sum) = (max - min, max + min);
    let lightness = short(round(0.5 * sum));
    if delta == 0. {
        return [-1, 0, lightness];
    }
    let saturation = delta / if sum < WHOLE { sum } else { 2. * WHOLE - sum };
    [hue(color, max, delta), short(round(saturation * WHOLE)), lightness]
}

/// QColor::fromHsl and toRgb
fn from_hsl([hue, saturation, lightness]: Triple) -> [u16; 3] {
    let (saturation, lightness) = (saturation as u16 * 0x101, lightness as u16 * 0x101);
    if saturation == 0 || hue == -1 {
        return [lightness; 3];
    } else if lightness == 0 {
        return [0; 3];
    }
    let h = (hue % 360 * 100) as f32 / 36000.;
    let (s, l) = (saturation as f32 / WHOLE, lightness as f32 / WHOLE);
    let high = if l < 0.5 { l * (1. + s) } else { l + s - l * s };
    let low = 2. * l - high;
    [h + 1. / 3., h, h - 1. / 3.].map(|third| {
        let third = if third < 0. {
            third + 1.
        } else if third > 1. {
            third - 1.
        } else {
            third
        };
        let six = third * 6.;
        let part = if six < 1. {
            low + (high - low) * six
        } else if third * 2. < 1. {
            high
        } else if third * 3. < 2. {
            low + (high - low) * (2. / 3. - third) * 6.
        } else {
            low
        };
        match round(part * WHOLE) as u16 {
            1 => 0,
            part => part,
        }
    })
}

pub fn hsv(color: [u8; 3]) -> Triple {
    to_hsv(wide(color))
}

pub fn hsl(color: [u8; 3]) -> Triple {
    to_hsl(wide(color))
}

pub fn of_hsl(hsl: Triple) -> [u8; 3] {
    narrow(from_hsl(hsl))
}

/// The colour as light as `limits` let it be: ColorEditor::applyLimits
pub fn limited(color: [u8; 3], limits: (i32, i32)) -> [u8; 3] {
    let [hue, saturation, lightness] = hsl(color);
    let clamped = lightness.clamp(limits.0, limits.1);
    if clamped == lightness { color } else { of_hsl([hue, saturation, clamped]) }
}

/// What a theme tells its colorizer: ColorizerFrom
pub struct Scheme {
    /// The accent that the palette of the theme is made around
    pub accent: u32,
    /// How dark and how light another accent may be: lightnessMin and lightnessMax
    pub light: (i32, i32),
    /// keepContrast: what has to be told from what is under it, the colour
    /// under it, and what it becomes when the two come too close
    pub keep: &'static [(&'static str, u32, u32)],
}

/// keepContrast of the tinted night theme
pub const KEEP_TINTED: &[(&str, u32, u32)] = &[
    ("activeButtonFg", 0x2f6ea5, 0x17212b),
    ("profileVerifiedCheckFg", 0x5288c1, 0x17212b),
    ("overviewCheckFgActive", 0x5288c1, 0x17212b),
    ("historyFileInIconFg", 0x3f96d0, 0x182533),
    ("historyFileInIconFgSelected", 0x6ab4f4, 0x2e70a5),
    ("historyFileInRadialFg", 0x3f96d0, 0x182533),
    ("historyFileInRadialFgSelected", 0x6ab4f4, 0x2e70a5),
    ("historyFileOutIconFg", 0x4c9ce2, 0x2b5278),
    ("historyFileOutIconFgSelected", 0x58abf3, 0x2e70a5),
    ("historyFileOutRadialFg", 0x4c9ce2, 0x2b5278),
    ("historyFileOutRadialFgSelected", 0x58abf3, 0x2e70a5),
];

/// keepContrast of the night theme
pub const KEEP_NIGHT: &[(&str, u32, u32)] = &[
    ("activeButtonFg", 0x2da192, 0x282e33),
    ("profileVerifiedCheckFg", 0x3fc1b0, 0x282e33),
    ("overviewCheckFgActive", 0x3fc1b0, 0x282e33),
];

/// kColorizeIgnoredKeys: what keeps its colour whatever the accent is
fn ignored(name: &str) -> bool {
    const ALONE: [&str; 6] =
        ["boxTextFgGood", "boxTextFgError", "callIconFg", "settingsIconBgArchive", "premiumIconBg1", "premiumIconBg2"];
    // historyPeer1NameFg to historyPeer8UserpicBg2, msgFile1Bg to msgFile4BgSelected
    let numbered = |start: &str, numbers: &str, ends: &[&str]| {
        let rest = name.strip_prefix(start).unwrap_or_default();
        rest.starts_with(|number| numbers.contains(number)) && ends.contains(&&rest[1..])
    };
    // mediaviewFileRedCornerFg and the three others
    let corner = name.strip_prefix("mediaviewFile").and_then(|rest| rest.strip_suffix("CornerFg"));
    ALONE.contains(&name)
        || corner.is_some_and(|color| ["Red", "Yellow", "Green", "Blue"].contains(&color))
        || numbered("historyPeer", "12345678", &["NameFg", "NameFgSelected", "UserpicBg", "UserpicBg2"])
        || numbered("msgFile", "1234", &["Bg", "BgDark", "BgOver", "BgSelected"])
        || numbered("settingsIconBg", "1234568", &[""])
        || numbered("premiumButtonBg", "123", &[""])
}

/// Moves what is near the accent of a theme to another accent.
pub struct Colorizer {
    was: Triple,
    now: Triple,
    keep: &'static [(&'static str, u32, u32)],
}

impl Colorizer {
    /// ColorizerFrom and ApplyColorizerAccent
    pub fn new(scheme: &Scheme, accent: u32) -> Self {
        let [hue, saturation, lightness] = hsl(rgb(accent));
        let limited = lightness.clamp(scheme.light.0, scheme.light.1);
        let now = match limited == lightness {
            true => hsv(rgb(accent)),
            false => to_hsv(from_hsl([hue, saturation, limited])),
        };
        Self { was: hsv(rgb(scheme.accent)), now, keep: scheme.keep }
    }

    /// The colour by its hue, saturation and value, if it is near the accent
    fn moved(&self, [hue, saturation, value]: Triple) -> Option<Triple> {
        let ([was_hue, was_saturation, was_value], [now_hue, now_saturation, now_value]) = (self.was, self.now);
        if (hue - was_hue).abs() >= NEAR {
            return None;
        }
        // What is between the old accent and the limit stays between the new one and the limit.
        let stretch = |part: i32, was: i32, now: i32| (now * (255 - was) + (part - was) * (255 - now)) / (255 - was);
        let saturation = if saturation > was_saturation && now_saturation > was_saturation {
            stretch(saturation, was_saturation, now_saturation)
        } else if saturation != was_saturation && was_saturation != 0 {
            saturation * now_saturation / was_saturation
        } else {
            now_saturation
        };
        let value = if value > was_value {
            stretch(value, was_value, now_value)
        } else if value < was_value {
            value * now_value / was_value
        } else {
            now_value
        };
        Some([(hue + now_hue - was_hue + 360) % 360, saturation, value])
    }

    /// A colour that belongs to no name, as exactly as QColor keeps it
    fn plain_wide(&self, color: [u8; 3]) -> [u16; 3] {
        self.moved(hsv(color)).map_or(wide(color), from_hsv)
    }

    /// The colour behind the chats, which is the picture of a theme
    pub fn plain(&self, color: [u8; 3]) -> [u8; 3] {
        narrow(self.plain_wide(color))
    }

    /// The background of the tile of a theme, its two messages and its radio
    /// button, which stays apart from the background: ColorsFromScheme and
    /// CloudListCheck::ensureContrast
    pub fn tile(&self, [back, sent, received, radio]: [[u8; 3]; 4]) -> [[u8; 3]; 4] {
        let back = self.plain(back);
        let [r, g, b, _] = apart_wide(self.plain_wide(radio), 255, back);
        [back, self.plain(sent), self.plain(received), [r, g, b]]
    }

    /// The colour of a name of the palette
    pub fn named(&self, name: &str, [r, g, b, a]: Rgba) -> Rgba {
        let color = [r, g, b];
        if ignored(name) {
            return [r, g, b, a];
        }
        let was = hsv(color);
        let moved = self.moved(was);
        let lightness = |[_, saturation, value]: Triple| value - value * saturation / 511;
        let hsv_of = |color: u32| {
            let color = hsv(rgb(color));
            self.moved(color).unwrap_or(color)
        };
        let [r, g, b] = match self.keep.iter().find(|(key, ..)| *key == name) {
            Some(&(_, under, instead))
                if (lightness(moved.unwrap_or(was)) - lightness(hsv_of(under))).abs() < APART =>
            {
                narrow(from_hsv(hsv_of(instead)))
            }
            _ => moved.map_or(color, |moved| narrow(from_hsv(moved))),
        };
        [r, g, b, a]
    }
}

/// `#rrggbb` or `#rrggbbaa`
pub fn hex(value: &str) -> Option<Rgba> {
    let hex = value.strip_prefix('#')?;
    let number = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some((number << 8 | 0xff).to_be_bytes()),
        8 => Some(number.to_be_bytes()),
        _ => None,
    }
}

/// The palette with a theme over it and another accent in both, as LoadTheme
/// and palette::finalize put it together when they have a colorizer: the
/// theme is read line by line, and a name that it leaves out takes the
/// colour after `|` in the palette, which has followed the accent by then.
pub fn load(base: &str, theme: &str, with: &Colorizer) -> HashMap<String, Rgba> {
    let base: Vec<(&str, &str)> = super::lines(base).collect();
    let known: std::collections::HashSet<&str> = base.iter().map(|(name, _)| *name).collect();
    // Status::Loaded: what the theme says and what has followed the accent
    let mut loaded: HashMap<&str, Rgba> = HashMap::new();
    // Names of the theme that the palette does not have stand for their values.
    let mut unsupported: HashMap<&str, &str> = HashMap::new();
    for (name, value) in super::lines(theme) {
        let value = unsupported.get(value).copied().unwrap_or(value);
        if !known.contains(name) {
            unsupported.insert(name, value);
        } else if let Some(color) = hex(value) {
            loaded.insert(name, with.named(name, color));
        } else if let Some(color) = loaded.get(value).copied() {
            loaded.insert(name, color);
        }
    }
    // Status::Created: what the accent leaves alone, as the palette has it
    let mut created: HashMap<&str, Rgba> = HashMap::new();
    let mut raw: HashMap<&str, Rgba> = HashMap::new();
    for (name, value) in base {
        let (value, instead) = value.split_once('|').map_or((value, None), |(value, instead)| {
            (value.trim(), Some(instead.trim()))
        });
        let (own, instead) = match hex(value) {
            Some(own) => (own, instead),
            None => (raw.get(value).copied().unwrap_or_default(), Some(value)),
        };
        raw.insert(name, own);
        if loaded.contains_key(name) {
            continue;
        }
        if let Some(color) = instead.and_then(|instead| loaded.get(instead)).copied() {
            loaded.insert(name, color);
        } else if ignored(name) {
            created.insert(name, own);
        } else {
            loaded.insert(name, with.named(name, own));
        }
    }
    created.into_iter().chain(loaded).map(|(name, color)| (name.to_string(), color)).collect()
}

/// EnsureContrast of style_core.cpp: `over` when it stands out against
/// `under`, and lighter or darker when it does not
pub fn apart([r, g, b, a]: Rgba, [under_r, under_g, under_b, _]: Rgba) -> Rgba {
    apart_wide(wide([r, g, b]), a, [under_r, under_g, under_b])
}

/// The same for a colour that QColor has just made and keeps in 16 bits
fn apart_wide(wide: [u16; 3], alpha: u8, under: [u8; 3]) -> Rgba {
    /// kMinContrastAlpha, kContrastDeltaL
    const LEAST: u8 = 64;
    const STEP: i32 = 64;
    let over = narrow(wide);
    let [r, g, b] = [0, 1, 2].map(|part| over[part] as i32 - under[part] as i32);
    let mean = (over[0] as i32 + under[0] as i32) / 2;
    // kMinContrastDistance
    let good = (((512 + mean) * r * r) >> 8) + 4 * g * g + (((767 - mean) * b * b) >> 8) > 64 * 64 * 4;
    if alpha >= LEAST && good {
        return [over[0], over[1], over[2], alpha];
    }
    let [hue, saturation, light] = to_hsl(wide);
    let under = hsl(under)[2];
    let light = if light > under && light + STEP <= 255 {
        light + STEP
    } else if light < under && light - STEP >= 0 {
        light - STEP
    } else if under > 128 {
        under - STEP
    } else {
        under + STEP
    };
    let [r, g, b] = of_hsl([hue, saturation, light]);
    [r, g, b, alpha.max(LEAST)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_counted_as_qcolor_counts_them() {
        // QColor(...).getHsv() and getHsl() of Qt 6
        assert_eq!(hsv(rgb(0x40a7e3)), [202, 183, 227]);
        assert_eq!(hsl(rgb(0x40a7e3)), [202, 190, 146]);
        assert_eq!(hsv(rgb(0x5288c1)), [210, 147, 193]);
        assert_eq!(hsv(rgb(0x3fc1b0)), [172, 172, 193]);
        assert_eq!(hsv(rgb(0x808080)), [-1, 0, 128]);
        assert_eq!(hsl(rgb(0xdea922)), [43, 189, 128]);
        // QColor::fromHsv(...).getRgb() and fromHsl
        assert_eq!(narrow(from_hsv([202, 183, 227])), rgb(0x40a7e3));
        assert_eq!(narrow(from_hsv([-1, 0, 128])), rgb(0x808080));
        assert_eq!(of_hsl([43, 188, 160]), rgb(0xe6be5a));
        assert_eq!(of_hsl([210, 255, 64]), rgb(0x004080));
    }

    #[test]
    fn only_the_listed_names_keep_their_colour() {
        for name in ["historyPeer1NameFg", "historyPeer8UserpicBg2", "msgFile4BgSelected", "settingsIconBg8"] {
            assert!(ignored(name), "{name}");
        }
        for name in ["historyPeerUserpicFg", "msgFileInBg", "settingsIconBg7", "premiumIconBg3", "windowBg"] {
            assert!(!ignored(name), "{name}");
        }
        let names = super::super::lines(super::super::BASE).filter(|(name, _)| ignored(name));
        assert_eq!(names.count(), 68);
    }
}
