//! The shadows of Telegram Desktop, as GPUI draws them: one that it blurs
//! itself, and its pictures of shadows, measured.

use crate::kit::theme::c;
use gpui::{BoxShadow, px};

/// defaultBoxShadow, under a menu and under a panel that opens from a corner:
/// blurRadius 5, offset (0, 1), opacity 0.25. BlurLargeImage blurs with a
/// stack of that radius, which spreads like the deviation 2.4 that GPUI asks for.
pub fn menu() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(1.), c("windowShadowFg").opacity(0.25)).blur_radius(px(2.4))]
}

/// boxRoundShadow around a box, a layer and the main menu: the pictures
/// round_shadow_box_* reach 10 and are 35, 29 and 23 of 255 dark below, beside
/// and above the edge. That is a blur of the deviation 4.3 that lies 1 lower
/// and is a quarter solid at its darkest.
pub fn layer() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(1.), c("windowShadowFg").opacity(0.25)).blur_radius(px(4.3))]
}

/// connecting_*_shadow, 77 of 255 under the plate about the connection: 61, 26
/// and 8 below it, 35 and 8 beside it, 20 above it.
pub fn plate() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(1.), c("windowShadowFg").opacity(0.3)).blur_radius(px(1.2))]
}

/// history_down_shadow under a round button: its own circle, one lower.
pub fn button() -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(1.), c("historyToDownShadow"))]
}
