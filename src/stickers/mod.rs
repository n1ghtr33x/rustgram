//! The panel of emoji, stickers and GIFs, and sticker sets.

// wave6-panel-hooks.patch calls what waits here, and takes this line away.
#![allow(dead_code)]

pub mod ask;
pub mod custom;
pub mod footer;
pub mod group_set;
pub mod moods;
pub mod options;
pub mod panel;
pub mod panel_find;
pub mod preview;
pub mod sets;
pub mod skins;
pub mod sticker_maker;
