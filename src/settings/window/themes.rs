//! The themes: their tiles in the settings of chats with the accent colours
//! under them, the night mode of the main menu, and the automatic night mode
//! that follows Windows.

use super::*;
use crate::{
    kit::boxes::Dialog,
    kit::lang::t,
    kit::theme::{Theme, Themes, c},
    ui::Rustgram,
};
use gpui::{AnimationExt, Context, Div, Hsla, Stateful, Window, div, px, rgb};

/// settingsAccentColorSize
const CIRCLE: f32 = 24.;

/// PaintRoundColorButton: a circle of an accent colour. The chosen one has a
/// ring of settingsAccentColorLine in it, settingsAccentColorSkip from the
/// edge, which comes from outside in twice the time of a radio button.
fn accent_circle(at: usize, color: u32, on: bool) -> Stateful<Div> {
    let ring = div().absolute().rounded_full().border(px(3.));
    let ring = crate::kit::anim::follow(("accent-ring", at), [f32::from(on)], 240, ring, |el, [t]| {
        // The middle of the line is 1.5 outside of the circle at first and 4 inside of it at last.
        let edge = px(5.5 * t - 3.);
        el.left(edge).top(edge).right(edge).bottom(edge).border_color(c("boxBg").opacity(t))
    });
    accent_button(("accent", at)).bg(rgb(color)).child(ring)
}

/// PaintCustomButton: seven of the colours as small circles, one in the middle
/// and six around it. It opens the box for a colour of the user's own.
fn accent_custom(colors: &[u32]) -> Stateful<Div> {
    let small = CIRCLE / 8.;
    let dot = |at: usize| {
        let angle = (at as f32 - 1.) * std::f32::consts::FRAC_PI_3;
        let (x, y) = if at == 0 { (0., 0.) } else { (angle.cos(), angle.sin()) };
        let place = |part: f32| px(CIRCLE * (1. + part * (1. - 2. * small / CIRCLE)) / 2. - small);
        div().absolute().left(place(x)).top(place(y)).size(px(small * 2.)).rounded_full().bg(rgb(colors[at]))
    };
    accent_button("accent-custom").children((0..7).map(dot))
}

/// What both have: the size, the hand, and the keys as `ui::key_stop` gives
/// them, with a look of the focus that leaves the colour.
fn accent_button(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .relative()
        .size(px(CIRCLE))
        .rounded_full()
        .cursor_pointer()
        .tab_index(0)
        .focus_visible(|s| s.opacity(0.6))
        .on_any_mouse_down(|_, window, _| window.prevent_default())
}

/// defaultRadio as CloudListCheck paints it over a tile: a ring of 20 with a
/// dot of 10, settingsThemeRadioBottom above the lower edge.
fn tile_radio(theme: Theme, color: Hsla, on: bool) -> Div {
    let ring = color.opacity(if on { 1. } else { 192. / 255. });
    let dot = div().rounded_full().bg(color).with_spring(
        format!("theme-radio-{}", theme.name()),
        crate::kit::anim::spring(on),
        |el, p| el.size(px(10. * p.0.clamp(0., 1.))),
    );
    div().absolute().left_0().right_0().bottom(px(13.)).flex().justify_center().child(
        div()
            .size(px(20.))
            .rounded_full()
            .border_2()
            .border_color(ring)
            .flex()
            .items_center()
            .justify_center()
            .child(dot),
    )
}

impl Rustgram {
    /// SetupDefaultThemes: a tile of settingsTheme for every theme, spread over the row.
    pub fn theme_tiles(&self, cx: &mut Context<Self>) -> Div {
        let themes = self.layout.themes;
        let now = themes.theme();
        let tile = |theme: Theme| -> Stateful<Div> {
            let on = theme == now && !themes.own();
            let name = match theme {
                Theme::Classic => t("lng_settings_theme_classic"),
                Theme::Day => t("lng_settings_theme_day"),
                Theme::Tinted => t("lng_settings_theme_tinted"),
                Theme::Night => t("lng_settings_theme_night"),
                Theme::Claude => t("own_theme_claude"),
            };
            let [back, sent, received, radio] = themes.preview(theme).map(|color| Hsla::from(rgb(color)));
            // settingsThemeBubbleSize, settingsThemeBubbleRadius
            let bubble = |color: Hsla| div().absolute().w(px(40.)).h(px(14.)).rounded(px(2.)).bg(color);
            div()
                .id(theme.name())
                .flex_1()
                .min_w_0()
                .max_w(px(80.)) // settingsThemePreviewSize
                .flex()
                .flex_col()
                .items_center()
                .cursor_pointer()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(92.))
                        .rounded(px(6.)) // roundRadiusLarge
                        .bg(back)
                        // settingsThemeBubblePosition, settingsThemeBubbleSkip
                        .child(bubble(received).left(px(6.)).top(px(8.)))
                        .child(bubble(sent).right(px(6.)).top(px(28.)))
                        .child(tile_radio(theme, radio, on)),
                )
                .child(
                    // textPosition is 99 below the top of the tile.
                    div()
                        .mt(px(7.))
                        .max_w_full()
                        .truncate()
                        .text_color(c(if on { "windowActiveTextFg" } else { "windowSubTextFg" }))
                        .child(name),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.theme_choose(theme, window, cx)))
        };
        // settingsThemesTopSkip, the sides of settingsButtonNoIcon, settingsThemeMinSkip
        div()
            .flex_none()
            .px(px(22.))
            .pt(px(10.))
            .pb(px(8.))
            .flex()
            .justify_between()
            .gap(px(4.))
            .children(Theme::ALL.map(tile))
    }

    /// ColorsPalette: the accents of the theme that is on under the tiles, its
    /// own first, and a button for any other colour. A colour of the user's
    /// own, or that of Windows, stands in the place of the last one. Claude
    /// has no other accents, and neither has a theme from a file.
    pub fn theme_accents(&self, cx: &mut Context<Self>) -> Option<Div> {
        let themes = self.layout.themes;
        let theme = themes.theme();
        let mut list = theme.accents().filter(|_| !themes.own())?;
        let now = themes.accent(theme).unwrap_or(list[0]);
        let chosen = list.iter().position(|accent| *accent == now).unwrap_or(list.len() - 1);
        list[chosen] = now;
        let circles = list.into_iter().enumerate().map(|(at, accent)| {
            accent_circle(at, accent, at == chosen)
                .on_click(cx.listener(move |this, _, _, cx| this.theme_accent_choose(accent, cx)))
        });
        let custom = accent_custom(&list).on_click(cx.listener(move |this, _, window, cx| {
            this.accent_ask(now, theme.accent_limits(), None, window, cx)
        }));
        // defaultVerticalListSkip twice above and once below, the sides of settingsButtonNoIcon
        let row = div().flex_none().px(px(22.)).pt(px(12.)).pb(px(6.)).flex().justify_between();
        Some(row.children(circles).child(custom))
    }

    /// A circle, or «Save» of the box: the theme is applied anew with this
    /// accent and with its own wallpaper, as a tile applies it.
    pub fn theme_accent_choose(&mut self, accent: u32, cx: &mut Context<Self>) {
        self.theme_change(|themes| themes.choose_accent(accent), cx);
        self.wallpaper_of_theme(self.layout.themes.dark, cx);
    }

    /// Under the circles: whether the theme takes the accent colour of
    /// Windows, a check box of settingsCheckbox in settingsCheckboxPadding. A
    /// theme without accents has no such choice, and neither has a Windows
    /// that tells no colour: IsSystemAccentColorSupported.
    pub fn theme_system_accent_row(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let themes = self.layout.themes;
        themes.theme().accents().filter(|_| !themes.own()).and(crate::kit::theme::system_accent())?;
        let label = t("lng_settings_theme_system_accent_color").to_string();
        // Its text is 15 from the square, and nothing stands above it here.
        let check = crate::kit::boxes::checkbox("system-accent", label, themes.system_accent, scale);
        let check = check.mt(px(0.)).gap(px(15.)).on_click(cx.listener(|this, _, _, cx| {
            // The theme is applied anew, as after a circle, with the colour
            // that Windows has at this moment.
            crate::kit::theme::note_system_accent();
            this.theme_change(|themes| themes.system_accent = !themes.system_accent, cx);
            this.wallpaper_of_theme(this.layout.themes.dark, cx);
        }));
        Some(div().flex_none().flex().pl(px(22.)).pr(px(10.)).py(px(10.)).child(check))
    }

    /// The window has come to the front, and Windows may have another accent
    /// colour by now: a theme that takes it is applied anew, as
    /// ChatBackground does it when the palette of the system has changed.
    pub fn theme_follow_accent(&mut self, cx: &mut Context<Self>) {
        let themes = self.layout.themes;
        if crate::kit::theme::note_system_accent() && themes.system_accent && themes.theme().accents().is_some() {
            self.theme_change(|_| {}, cx);
            self.wallpaper_of_theme(themes.dark, cx);
        }
    }

    /// The row under the tiles: whether Windows turns the night mode on and off.
    pub fn theme_auto_row(&self, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let value = match self.layout.themes.auto {
            true => t("lng_settings_auto_night_mode_on"),
            false => t("lng_settings_auto_night_mode_off"),
        };
        let name = t("lng_settings_auto_night_mode");
        page_row("auto-night", "menu_night_mode", name, value.into(), scale).on_click(cx.listener(
            |this, _, _, cx| {
                this.theme_change(
                    |themes| {
                        themes.auto = !themes.auto;
                        themes.follow_system();
                    },
                    cx,
                )
            },
        ))
    }

    /// Notifications have windows of their own, which change with the main one.
    fn theme_change(&mut self, change: impl FnOnce(&mut Themes), cx: &mut Context<Self>) {
        self.change_layout(|layout| change(&mut layout.themes), cx);
        cx.refresh_windows();
    }

    /// Whether the user may turn day into night: not while Windows does that,
    /// nightModeChangeAllowed. Otherwise offers to end that and to go on with
    /// `theme`, or with the other time of day: ToggleNightModeWithConfirmation.
    fn theme_may_turn(&mut self, theme: Option<Theme>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.layout.themes.auto {
            self.drawer = false;
            self.ask(Dialog::AutoNight(theme), window, cx);
        }
        !self.layout.themes.auto
    }

    /// «Disable» of that offer: Windows decides no longer, and what was asked for is done.
    pub fn theme_auto_off(&mut self, theme: Option<Theme>, cx: &mut Context<Self>) {
        self.theme_change(
            |themes| {
                themes.auto = false;
                match theme {
                    Some(theme) => themes.choose(theme),
                    None => themes.dark = !themes.dark,
                }
            },
            cx,
        );
        // The night mode alone leaves the wallpapers of the day and of the night as they are.
        if let Some(theme) = theme {
            self.wallpaper_of_theme(theme.is_dark(), cx);
        }
    }

    /// A tile: the theme takes its place in the day or in the night, and with
    /// it comes its own wallpaper for that time, as ApplyDefaultWithPath does it.
    fn theme_choose(&mut self, theme: Theme, window: &mut Window, cx: &mut Context<Self>) {
        if theme.is_dark() == self.layout.themes.dark || self.theme_may_turn(Some(theme), window, cx) {
            self.theme_change(|themes| themes.choose(theme), cx);
            self.wallpaper_of_theme(theme.is_dark(), cx);
        }
    }

    /// «Night Mode» of the main menu
    pub fn theme_toggle_night(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.theme_may_turn(None, window, cx) {
            self.theme_change(|themes| themes.dark = !themes.dark, cx);
        }
    }

    /// Windows has become dark or light.
    pub fn theme_follow_system(&mut self, cx: &mut Context<Self>) {
        if self.layout.themes.auto {
            self.theme_change(Themes::follow_system, cx);
        }
    }
}
