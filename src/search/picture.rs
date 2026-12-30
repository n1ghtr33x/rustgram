//! The moving pictures of the program itself, for lists with nothing in them:
//! Settings::CreateLottieIcon, which plays once and stays.

use crate::{media::power, ui::Rustgram};
use gpui::{Div, ObjectFit, RenderImage, div, img, prelude::*, px};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

const PICTURES: [(&str, &[u8]); 3] = [
    ("noresults", include_bytes!("../../assets/animations/noresults.tgs")),
    ("search", include_bytes!("../../assets/animations/search.tgs")),
    ("no_chats", include_bytes!("../../assets/animations/no_chats.tgs")),
];

/// One of them in its place: which one it is, whether it has come to its end,
/// and the frame that is shown
#[derive(Default)]
pub struct Once {
    name: Cell<&'static str>,
    over: Cell<bool>,
    last: RefCell<Option<Arc<RenderImage>>>,
}

impl Rustgram {
    /// The picture `name` in the place `once`. There is none while the
    /// computer saves power.
    pub fn own_picture(&self, once: &Once, name: &'static str, side: f32, scale: f32) -> Option<Div> {
        if power::saves(power::INTERFACE) {
            return None;
        }
        let at = PICTURES.iter().position(|(known, _)| *known == name)?;
        // The numbers of files are above zero.
        let file = i32::MIN + at as i32;
        if once.name.replace(name) != name {
            once.over.set(false);
            once.last.take();
            self.motions.restart(file);
        }
        if !once.over.get() {
            // The player reads files.
            let folder = self.layout.folder().join("animations");
            let path = folder.join(format!("{name}.tgs"));
            if !path.exists() {
                std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, PICTURES[at].1)).ok()?;
            }
            match self.motions.of(power::INTERFACE).once(file, &path, (side * scale, side * scale)) {
                Some(frame) => drop(once.last.replace(Some(frame))),
                None => once.over.set(once.last.borrow().is_some()),
            }
        }
        let frame = once.last.borrow().clone();
        Some(div().flex_none().size(px(side)).children(frame.map(|frame| img(frame).size_full().object_fit(ObjectFit::Contain))))
    }
}
