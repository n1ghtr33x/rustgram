//! The scale of the interface: that of Windows, or one of one's own, with a
//! message that shows it before the line is let go.
//! settings_main.cpp SetupInterfaceScale, settings_scale_preview.cpp

use super::rows::*;
use crate::{
    kit::{anim, backdrop, icons::icon, lang::t, scale as whole, shadow, theme::c},
    ui::{Rustgram, avatar},
};
use gpui::{prelude::*, *};

const PLACE: &str = "scale-sample";

/// The part of the line that ends at `most` for a percent, and back
fn part(percent: u32, most: u32) -> f32 {
    (percent.clamp(whole::LEAST, most) - whole::LEAST) as f32 / (most - whole::LEAST) as f32
}

fn percent(part: f32, most: u32) -> u32 {
    let steps = (most - whole::LEAST) / whole::STEP;
    whole::LEAST + (part.clamp(0., 1.) * steps as f32).round() as u32 * whole::STEP
}

impl Rustgram {
    /// `scale` is that of the window, which is the one that is chosen.
    pub fn scale_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(settings) = &self.settings else { return Vec::new() };
        let (tried, dense) = (settings.scale_tried, settings.dense.max(1));
        let (chosen, most) = (whole::percent(), whole::most(dense));
        let auto = chosen.is_none();
        let now = (scale * 100. / dense as f32).round() as u32;
        let shown = tried.or(chosen).unwrap_or(now).min(most);
        // What Windows says needs no rounding.
        let label = if tried.or(chosen).is_some() { shown * dense } else { (scale * 100.).round() as u32 };
        let words = t("lng_settings_default_scale");
        let usual = page_row("settings-scale", "menu_show_in_chat", words, String::new(), scale)
            .child(switch("settings-scale-switch", auto))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.scale_choose(auto.then(|| percent(part(now, most), most)), cx);
            }));
        let line = div()
            .relative()
            .flex_none()
            .pl(px(60.)) // settingsScalePadding
            .pr(px(22.))
            .pt(px(7.))
            .pb(px(4.))
            .h(px(31.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(slider_of(
                "settings-scale-line",
                part(shown, most),
                ((most - whole::LEAST) / whole::STEP) as usize,
                cx.listener(move |this, (at, done): &(f32, bool), _, cx| {
                    let to = percent(*at, most);
                    if let Some(settings) = &mut this.settings {
                        settings.scale_tried = (!done).then_some(to);
                    }
                    if *done {
                        this.scale_choose(Some(to), cx);
                    }
                    cx.notify();
                }),
            ))
            .child(div().w(px(40.)).text_color(c("windowActiveTextFg")).child(format!("{label}%")))
            // Over the mark of the slider, which goes 15 px less than its line.
            .child(div().absolute().top_0().left(px(60. + 7.5)).right(px(22. + 48. + 7.5)).child(
                div().absolute().top_0().left(relative(part(shown, most))).child(
                    deferred(
                        anchored()
                            .anchor(Anchor::BottomCenter)
                            .snap_to_window_with_margin(px(8.))
                            .child(self.scale_sample(tried.is_some(), (shown * dense) as f32 / 100. / scale, scale)),
                    )
                    .with_priority(2),
                ),
            ));
        vec![usual.into_any_element(), line.into_any_element()]
    }

    /// The whole program changes at once: nothing has to be started again.
    fn scale_choose(&mut self, percent: Option<u32>, cx: &mut Context<Self>) {
        self.change_layout(|layout| layout.scale = percent, cx);
        whole::change(percent, cx);
    }

    /// Back to a hundred percents from the main menu, when the settings may
    /// not fit into the screen any more: MainMenu::ResetScaleButton
    pub fn scale_reset(&self, scale: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let fg = c("mainMenuCloudFg");
        div()
            .id("menu-scale")
            .absolute()
            .top(px(8.))
            .right(px(8.))
            .h(px(32.)) // mainMenuCloudSize
            .pl(px(36.))
            .pr(px(12.))
            .rounded(px(16.))
            .cursor_pointer()
            .bg(c("mainMenuCloudBg"))
            .text_color(fg)
            .text_size(px(20.))
            .line_height(px(32.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(icon("settings_interface_scale", fg, scale).absolute().left(px(5.)).top(px(4.)))
            .child("100%")
            .on_click(cx.listener(|this, _, _, cx| this.scale_choose(Some(100), cx)))
    }

    /// A message `by` times as large as here, over the line while it is held.
    /// It comes out of the line and goes back in slideWrapDuration.
    fn scale_sample(&self, held: bool, by: f32, scale: f32) -> impl IntoElement + use<> {
        let paper = backdrop::common(&self.layout);
        // The picture is that of the user, and before signing in there is none.
        let me = self.people.get(&self.me).filter(|_| self.login.is_none()).cloned();
        let me = me.map(|me| (self.me, self.files.get(&me.photo).cloned(), me.name));
        anim::follow(PLACE, [f32::from(held)], 150, div(), move |el, [seen]| {
            if seen == 0. {
                return el;
            }
            let by = by * (0.3 + 0.7 * seen);
            let n = move |n: f32| px(n * by);
            let bg = c("msgInBg");
            // The icons are drawn for the scale of the window.
            let tail = icon("bubble_tail", bg, scale).absolute().bottom_0().left(n(-6.)).w(n(6.)).h(n(10.));
            let reply = div()
                .mb(n(2.))
                .pl(n(8.))
                .pr(n(6.))
                .py(n(2.))
                .border_l(n(3.))
                .border_color(c("msgInReplyBarColor"))
                .rounded(n(5.))
                .bg(c("msgInReplyBarColor").opacity(0.12))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("msgInServiceFg"))
                        .child(t("own_scale_sample_name")),
                )
                .child(t("own_scale_sample_reply"));
            let bubble = div()
                .relative()
                .px(n(13.))
                .pt(n(7.))
                .pb(n(8.))
                .rounded(n(16.))
                .rounded_bl(px(0.))
                .bg(bg)
                .text_color(c("historyTextInFg"))
                .child(reply)
                .child(t("own_scale_sample_text"))
                .child(tail);
            let sample = div()
                .relative()
                .overflow_hidden()
                .rounded(n(6.))
                .child(backdrop::layer(PLACE, 0, paper.as_ref(), 0, false, backdrop::Lines::High))
                .child(
                    div()
                        .relative()
                        .px(n(20.))
                        .py(n(16.))
                        .flex()
                        .items_end()
                        .gap(n(7.))
                        .text_size(n(13.))
                        .line_height(n(18.))
                        .whitespace_nowrap()
                        .children(me.map(|(id, photo, name)| avatar(id, &name, photo.as_ref(), 33. * by)))
                        .child(bubble),
                );
            el.opacity(seen).pb(px(12.)).child(div().rounded(n(6.)).shadow(shadow::layer()).child(sample))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{part, percent, whole};

    #[test]
    fn every_step_has_its_place() {
        for most in [200, 300] {
            for step in (whole::LEAST..=most).step_by(whole::STEP as usize) {
                assert_eq!(percent(part(step, most), most), step);
                assert_eq!(whole::known(step), Some(step));
            }
        }
        assert_eq!([percent(-1., 300), percent(2., 300), percent(0.301, 300)], [50, 300, 125]);
    }
}
