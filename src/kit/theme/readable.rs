//! Messages stay readable after their theme has taken another accent:
//! EnsureBubblesReadable of Telegram Desktop (ui/chat/chat_theme_readability.cpp
//! and ui/color_contrast.cpp), which moves colours along their lightness in
//! OKLab until they are as far from each other as the theme had them.

use super::colorize::Rgba;
use std::{collections::HashMap, f64::consts::PI};

type Palette = HashMap<String, Rgba>;

/// kStep and kSteps: how far a colour is moved at a time, and how often
const STEP: f64 = 0.005;
const STEPS: i32 = 160;
/// kAlphaStep
const ALPHA_STEP: u8 = 8;
/// The link, the service text, the date, the monospace text, the bar of a
/// reply and the icon of a sent message: the roles of a side
const ROLES: usize = 6;

/// The least contrast of the text of a bubble, of the text of a selected one,
/// of each role selected and not, and of the names; and how far the selected
/// bubble has to be from the usual one
#[derive(Clone, Copy)]
struct Floors {
    bubble_text: f64,
    text: f64,
    separation: f64,
    selected: [f64; ROLES],
    unselected: [f64; ROLES],
    names: f64,
    names_unselected: f64,
}

/// GlobalFloors
fn global(dark: bool) -> Floors {
    let (separation, selected, names) = match dark {
        true => (0.10, [3.0, 3.0, 3.0, 3.0, 2.5, 3.0], 3.0),
        false => (0.06, [2.5, 2.2, 1.7, 2.4, 2.0, 1.7], 1.8),
    };
    Floors { bubble_text: 4.5, text: 4.5, separation, selected, unselected: selected, names, names_unselected: names }
}

/// The names of the colours of received or sent messages
struct Side {
    bg: String,
    bg_selected: String,
    text: String,
    text_selected: String,
    /// The roles in a selected bubble and in a usual one
    selected: Vec<String>,
    unselected: Vec<String>,
    /// What changes with the bubble, and with the selected one, when it has their colour
    bg_dependents: Vec<String>,
    dependents: Vec<String>,
    names: bool,
}

/// Incoming and Outgoing
fn side(out: bool) -> Side {
    let way = if out { "Out" } else { "In" };
    let role = |selected: bool| {
        let (end, bar) = if selected { ("Selected", "SelColor") } else { ("", "Color") };
        let mut roles = vec![
            format!("historyLink{way}Fg{end}"),
            format!("msg{way}ServiceFg{end}"),
            format!("msg{way}DateFg{end}"),
            format!("msg{way}MonoFg{end}"),
            format!("msg{way}ReplyBar{bar}"),
        ];
        roles.extend(out.then(|| format!("historyOutIconFg{end}")));
        roles
    };
    let files = |end: &str| {
        let mut files = vec![format!("historyFile{way}IconFg{end}"), format!("historyFile{way}RadialFg{end}")];
        files.extend((!out).then(|| format!("historyFileThumbIconFg{end}")));
        files
    };
    Side {
        bg: format!("msg{way}Bg"),
        bg_selected: format!("msg{way}BgSelected"),
        text: format!("historyText{way}Fg"),
        text_selected: format!("historyText{way}FgSelected"),
        selected: role(true),
        unselected: role(false),
        bg_dependents: files(""),
        dependents: files("Selected"),
        names: !out,
    }
}

fn name(i: usize, selected: bool) -> String {
    format!("historyPeer{i}NameFg{}", if selected { "Selected" } else { "" })
}

/// ToLab: lightness, a and b of OKLab
fn lab([r, g, b, _]: Rgba) -> [f64; 3] {
    let linear = |part: u8| {
        let value = part as f64 / 255.;
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (linear(r), linear(g), linear(b));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// Chroma and Hue
fn chroma_hue([_, a, b]: [f64; 3]) -> (f64, f64) {
    let hue = (b.atan2(a) * 180. / PI) % 360.;
    (a.hypot(b), if hue < 0. { hue + 360. } else { hue })
}

fn linear_of(lightness: f64, chroma: f64, hue: f64) -> [f64; 3] {
    let radians = hue * PI / 180.;
    let (a, b) = (chroma * radians.cos(), chroma * radians.sin());
    let l = lightness + 0.3963377774 * a + 0.2158037573 * b;
    let m = lightness - 0.1055613458 * a - 0.0638541728 * b;
    let s = lightness - 0.0894841775 * a - 1.2914855480 * b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}

/// FromLch: the colour, with less chroma when the screen cannot show it
fn of_lch(lightness: f64, mut chroma: f64, hue: f64) -> Rgba {
    // kGamutEpsilon, kGamutIterations
    let shown = |chroma: f64| linear_of(lightness, chroma, hue).iter().all(|part| (-1e-4..=1. + 1e-4).contains(part));
    if !shown(chroma) {
        let (mut low, mut high) = (0., chroma);
        for _ in 0..30 {
            let middle = (low + high) / 2.;
            if shown(middle) { low = middle } else { high = middle }
        }
        chroma = low;
    }
    let [r, g, b] = linear_of(lightness, chroma, hue).map(|part| {
        let part = part.clamp(0., 1.);
        let part = if part <= 0.0031308 { 12.92 * part } else { 1.055 * part.powf(1. / 2.4) - 0.055 };
        (part * 255.).round() as u8
    });
    [r, g, b, 255]
}

/// Make with NudgedHue: a darkened yellow reads as olive, so it turns amber or green.
fn make(lightness: f64, chroma: f64, hue: f64, nudge: bool) -> Rgba {
    // kOliveFrom, kOliveTo, kOliveLightness, kOliveRange, kOliveSplit, kOliveWarm, kOliveGreen
    let nudged = if !nudge || !(95. ..=125.).contains(&hue) || lightness >= 0.66 {
        hue
    } else {
        let progress = ((0.66 - lightness) / 0.18).min(1.);
        let target = if hue < 110. { 75. } else { 140. };
        hue + (target - hue) * progress
    };
    of_lch(lightness, chroma, nudged)
}

fn with_alpha([r, g, b, _]: Rgba, alpha: u8) -> Rgba {
    [r, g, b, alpha]
}

/// Composite: what is seen of `over` on `under`
fn composite(over: Rgba, under: Rgba) -> Rgba {
    if over[3] == 255 {
        return over;
    }
    let alpha = over[3] as f64 / 255.;
    let mix = |part: usize| (over[part] as f64 * alpha + under[part] as f64 * (1. - alpha)).round() as u8;
    [mix(0), mix(1), mix(2), 255]
}

fn luminance([r, g, b, _]: Rgba) -> f64 {
    // QColor::redF is a float.
    let map = |part: u8| {
        let value = (part as f32 * 257. / 65535.) as f64;
        if value <= 0.03928 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    map(r) * 0.2126 + map(g) * 0.7152 + map(b) * 0.0722
}

/// CountContrast
fn contrast(a: Rgba, b: Rgba) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// ContrastOver
fn contrast_over(over: Rgba, under: Rgba) -> f64 {
    contrast(composite(over, under), under)
}

/// DeltaE
fn distance(a: Rgba, b: Rgba) -> f64 {
    let (a, b) = (lab(a), lab(b));
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// EnsureContrast: the colour, lighter or darker until it is told from all
/// `backgrounds`, and less transparent when that is not enough
fn ensure(color: Rgba, backgrounds: &[Rgba], floor: f64) -> Rgba {
    let ok = |now: Rgba| backgrounds.iter().all(|background| contrast_over(now, *background) >= floor);
    if ok(color) {
        return color;
    }
    let lab = lab(color);
    let (chroma, hue) = chroma_hue(lab);
    let up = luminance(composite(color, backgrounds[0])) >= luminance(backgrounds[0]);
    let scan = |direction: f64| {
        (1..=STEPS)
            .map(|step| lab[0] + direction * step as f64 * STEP)
            .take_while(|lightness| (0. ..=1.).contains(lightness))
            .map(|lightness| with_alpha(make(lightness, chroma, hue, true), color[3]))
            .find(|now| ok(*now))
    };
    let opacify = |direction: f64| {
        let edge = make(if direction > 0. { 1. } else { 0. }, chroma, hue, true);
        let mut alpha = color[3];
        while alpha < 255 {
            alpha = alpha.saturating_add(ALPHA_STEP);
            if ok(with_alpha(edge, alpha)) {
                return Some(with_alpha(edge, alpha));
            }
        }
        None
    };
    let first = if up { 1. } else { -1. };
    [first, -first].into_iter().find_map(|direction| scan(direction).or_else(|| opacify(direction))).unwrap_or(color)
}

/// ChooseSelectedBg: the selected bubble, as near to its colour as the text
/// on it and the usual bubble let it be
fn selected_bg(stop: Rgba, selected: Rgba, text: Rgba, dark: bool, floors: &Floors) -> Rgba {
    let ok = |color: Rgba| contrast_over(text, color) >= floors.text && distance(color, stop) >= floors.separation;
    if ok(selected) {
        return selected;
    }
    let lab = lab(selected);
    let (chroma, hue) = chroma_hue(lab);
    // NearestFeasible
    let around = (1..=STEPS).flat_map(|step| [1., -1.].map(|sign| lab[0] + sign * step as f64 * STEP));
    let found = std::iter::once(lab[0])
        .chain(around.filter(|lightness| (0.05..=0.98).contains(lightness)))
        .map(|lightness| make(lightness, chroma, hue, dark))
        .find(|color| ok(*color));
    found.map_or(selected, |found| with_alpha(found, selected[3]))
}

/// Measure: how far apart the theme itself has the colours of a side
fn measure(theme: &Palette, side: &Side) -> Floors {
    let (stop, selected) = (theme[&side.bg], theme[&side.bg_selected]);
    let mut floors = Floors {
        bubble_text: contrast_over(theme[&side.text], stop),
        text: contrast_over(theme[&side.text_selected], selected),
        separation: distance(selected, stop),
        selected: [f64::MAX; ROLES],
        unselected: [f64::MAX; ROLES],
        names: 0.,
        names_unselected: 0.,
    };
    for (i, (on, off)) in side.selected.iter().zip(&side.unselected).enumerate() {
        floors.selected[i] = contrast_over(theme[on], selected);
        floors.unselected[i] = contrast_over(theme[off], stop);
    }
    if side.names {
        let least = |chosen: bool, under: Rgba| {
            (1..=8).map(|i| contrast_over(theme[&name(i, chosen)], under)).fold(f64::MAX, f64::min)
        };
        (floors.names, floors.names_unselected) = (least(true, selected), least(false, stop));
    }
    floors
}

/// Lowest: no floor is above what the theme itself has.
fn lowest(mut a: Floors, b: Floors) -> Floors {
    a.bubble_text = a.bubble_text.min(b.bubble_text);
    a.text = a.text.min(b.text);
    a.separation = a.separation.min(b.separation);
    for i in 0..ROLES {
        a.selected[i] = a.selected[i].min(b.selected[i]);
        a.unselected[i] = a.unselected[i].min(b.unselected[i]);
    }
    a.names = a.names.min(b.names);
    a.names_unselected = a.names_unselected.min(b.names_unselected);
    a
}

/// Replace: a new colour for a name, and for those that had the same one
fn replace(palette: &mut Palette, name: &str, now: Rgba, dependents: &[String]) {
    let was = palette[name];
    if now == was {
        return;
    }
    palette.insert(name.to_string(), now);
    for other in dependents.iter().filter(|other| palette[*other] == was).cloned().collect::<Vec<_>>() {
        palette.insert(other, now);
    }
}

/// SetContrasted
fn contrasted(palette: &mut Palette, name: &str, backgrounds: &[Rgba], floor: f64) {
    let now = ensure(palette[name], backgrounds, floor);
    palette.insert(name.to_string(), now);
}

/// EnsureSideReadable
fn side_readable(palette: &mut Palette, theme: &Palette, side: &Side, dark: bool) {
    let floors = lowest(global(dark), measure(theme, side));
    let bubble = ensure(palette[&side.bg], &[palette[&side.text]], floors.bubble_text);
    replace(palette, &side.bg, bubble, &side.bg_dependents);
    let selected = selected_bg(bubble, palette[&side.bg_selected], palette[&side.text_selected], dark, &floors);
    replace(palette, &side.bg_selected, selected, &side.dependents);
    for (i, role) in side.selected.iter().enumerate() {
        contrasted(palette, role, &[selected], floors.selected[i]);
    }
    for (i, role) in side.unselected.iter().enumerate() {
        contrasted(palette, role, &[bubble], floors.unselected[i]);
    }
    if side.names {
        for i in 1..=8 {
            contrasted(palette, &name(i, true), &[selected], floors.names);
            contrasted(palette, &name(i, false), &[bubble], floors.names_unselected);
        }
    }
}

/// EnsureBubblesReadable with a reference: `theme` is the palette before it
/// took another accent, and says how readable its messages were.
pub fn bubbles(palette: &mut Palette, theme: &Palette) {
    // IsDarkPalette
    let window = theme["windowBg"];
    let dark = contrast(window, [0, 0, 0, 255]) < contrast(window, [255; 4]);
    side_readable(palette, theme, &side(false), dark);
    side_readable(palette, theme, &side(true), dark);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_go_through_oklab_and_back() {
        for color in [[0x40, 0xa7, 0xe3, 255], [0xde, 0xa9, 0x22, 255], [0x17, 0x21, 0x2b, 255], [255; 4], [0, 0, 0, 255]] {
            let lab = lab(color);
            let (chroma, hue) = chroma_hue(lab);
            assert_eq!(of_lch(lab[0], chroma, hue), color);
        }
        // What no screen shows loses chroma and keeps its lightness.
        let vivid = of_lch(0.7, 0.4, 250.);
        assert!((lab(vivid)[0] - 0.7).abs() < 0.01, "{vivid:?}");
    }

    #[test]
    fn a_colour_is_moved_until_it_is_read() {
        let (white, grey) = ([255; 4], [0x99, 0x99, 0x99, 255]);
        assert_eq!(ensure(grey, &[white], 2.), grey);
        let darker = ensure(grey, &[white], 4.5);
        assert!(contrast(darker, white) >= 4.5 && contrast(darker, white) < 4.7, "{darker:?}");
        // A transparent colour that no lightness helps becomes less transparent.
        let faint = ensure([0, 0, 0, 16], &[white], 3.);
        assert!(faint[3] > 16 && contrast_over(faint, white) >= 3., "{faint:?}");
    }
}
