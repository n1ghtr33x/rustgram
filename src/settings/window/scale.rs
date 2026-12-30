//! The scale of the interface: that of Windows, or one of one's own, with a
//! message that shows it before the line is let go.
//! settings_main.cpp SetupInterfaceScale, settings_scale_preview.cpp

use super::rows::*;
use crate::{
    kit::{backdrop, icons::icon, lang::t, scale as whole, shadow, theme::c},
    ui::{Rustgram, avatar},
};
use gpui::{prelude::*, *};

const PLACE: &str = "scale-sample";

/// The part of the line for a percent, and back
fn part(percent: u32) -> f32 {
    (percent.clamp(whole::LEAST, whole::MOST) - whole::LEAST) as f32 / (whole::MOST - whole::LEAST) as f32
}

fn percent(part: f32) -> u32 {
    let steps = (whole::MOST - whole::LEAST) / whole::STEP;
    whole::LEAST + (part.clamp(0., 1.) * steps as f32).round() as u32 * whole::STEP
}

impl Rustgram {
    /// `scale` is that of the window, which is the one that is chosen.
    pub fn scale_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let auto = self.layout.scale.is_none();
        let now = (scale * 100.).round() as u32;
        let tried = self.settings.as_ref().and_then(|settings| settings.scale_tried);
        let shown = tried.or(self.layout.scale).unwrap_or(now);
        let words = t("lng_settings_default_scale");
        let usual = page_row("settings-scale", "menu_show_in_chat", words, String::new(), scale)
            .child(switch("settings-scale-switch", auto))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.scale_choose(auto.then(|| percent(part(now))), cx);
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
            .child(slider(
                "settings-scale-line",
                part(shown),
                cx.listener(|this, (at, done): &(f32, bool), _, cx| {
                    let to = percent(*at);
                    if let Some(settings) = &mut this.settings {
                        settings.scale_tried = (!done).then_some(to);
                    }
                    if *done {
                        this.scale_choose(Some(to), cx);
                    }
                    cx.notify();
                }),
            ))
            .child(div().w(px(40.)).text_color(c("windowActiveTextFg")).child(format!("{shown}%")))
            .children(tried.map(|tried| self.scale_sample(tried, scale)));
        vec![usual.into_any_element(), line.into_any_element()]
    }

    /// The whole program changes at once: nothing has to be started again.
    fn scale_choose(&mut self, percent: Option<u32>, cx: &mut Context<Self>) {
        if self.layout.scale != percent {
            self.change_layout(|layout| layout.scale = percent, cx);
            whole::change(percent, cx);
        }
    }

    /// A message as large as it would be with `percent`, over the line
    fn scale_sample(&self, percent: u32, scale: f32) -> impl IntoElement + use<> {
        let by = percent as f32 / 100. / scale;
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
        let face = avatar(5, t("own_scale_sample_name"), None, 33. * by);
        let paper = backdrop::common(&self.layout);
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
                    .child(face)
                    .child(bubble),
            );
        let place = div().pb(px(12.)).child(div().rounded(n(6.)).shadow(shadow::layer()).child(sample));
        let over = anchored().anchor(Anchor::BottomCenter).snap_to_window_with_margin(px(8.)).child(place);
        // Over the mark of the slider, which goes 15 px less than its line.
        div().absolute().top_0().left(px(60. + 7.5)).right(px(22. + 48. + 7.5)).child(
            div().absolute().top_0().left(relative(part(percent))).child(deferred(over).with_priority(2)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{part, percent, whole};

    #[test]
    fn every_step_has_its_place() {
        for step in (whole::LEAST..=whole::MOST).step_by(whole::STEP as usize) {
            assert_eq!(percent(part(step)), step);
            assert_eq!(whole::known(step), Some(step));
        }
        assert_eq!([percent(-1.), percent(2.), percent(0.126)], [100, 300, 125]);
    }
}
