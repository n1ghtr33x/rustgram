//! Bots: mini apps, payments, answers in the text field, and what a bot may
//! ask the user to choose.

pub mod about;
pub mod asks;
pub mod demo;
pub mod events;
pub mod files;
pub mod inline;
pub mod joining;
pub mod keys;
pub mod menus;
pub mod own;
pub mod panel;
pub mod pay;
pub mod storage;
pub mod webapp;
pub mod webview;

/// What an account keeps about its mini apps, besides the open windows
#[derive(Default)]
pub struct Bots {
    /// The list of the trusted ones has been read.
    known: bool,
    /// Another number for every window, and for every question over a page
    serial: u64,
    asked: u64,
    /// The app that opens now fills the screen.
    full: bool,
    /// Whether something was in the composer when it changed last
    filled: bool,
    /// What the apps have put on the disk since the start
    files: Vec<files::Taken>,
    /// What bots say about themselves, by their chats
    about: std::collections::HashMap<i64, about::About>,
    /// The last work with the storage of the apps
    storage: Option<gpui::Task<()>>,
}
