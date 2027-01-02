//! «Open with»: the programs that Windows has for a file, in a menu of our own.
//! UnsafeShowOpenWithDropdown of platform/win/file_utilities_win.cpp

use crate::{
    app::{files, hidden, lock},
    kit::{lang::t, theme::c},
    media::motion::opaque_bgra,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{AnyElement, Context, Pixels, Point, RenderImage, div, img, prelude::*, px};
use image::RgbaImage;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use windows::{
    Win32::{
        Graphics::Gdi::{
            BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
            GdiFlush, SelectObject,
        },
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDataObject},
        UI::{
            Shell::{
                BHID_DataObject, BHID_EnumAssocHandlers, IAssocHandler, IEnumAssocHandlers, IShellItem,
                SHCreateItemFromParsingName, SHDefExtractIconW, SHLoadIndirectString,
            },
            WindowsAndMessaging::{
                DI_NORMAL, DestroyIcon, DispatchMessageW, DrawIconEx, HICON, MSG, PM_REMOVE, PeekMessageW,
            },
        },
    },
    core::{HSTRING, PWSTR, Result},
};

/// The side of an icon in pixels: SM_CXSMICON on a screen of 200 per cent
const ICON: u32 = 32;

pub struct Program {
    name: String,
    /// By what Windows tells it from the others
    key: String,
    icon: Option<Arc<RenderImage>>,
}

/// The menu: the file, where it is open, and what is in it
pub struct Programs {
    path: PathBuf,
    at: Point<Pixels>,
    list: Vec<Program>,
}

/// Does something with COM, which begins and ends on this thread.
fn with_com<T>(work: impl FnOnce() -> T) -> T {
    // SAFETY: what COM has given to `work` is gone when it returns.
    unsafe {
        let begun = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let done = work();
        if begun {
            CoUninitialize();
        }
        done
    }
}

/// Words that Windows gives to keep
fn taken(words: PWSTR) -> String {
    if words.is_null() {
        return String::new();
    }
    // SAFETY: they end with a zero, and are given back once.
    unsafe {
        let text = String::from_utf16_lossy(words.as_wide());
        CoTaskMemFree(Some(words.0.cast()));
        text
    }
}

fn handlers(path: &Path) -> Result<(IShellItem, Vec<IAssocHandler>)> {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    // SAFETY: plain calls; each of them gives what it is asked for or an error.
    unsafe {
        let file: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        let all: IEnumAssocHandlers = file.BindToHandler(None, &BHID_EnumAssocHandlers)?;
        let mut found = Vec::new();
        loop {
            let mut next = [None];
            all.Next(&mut next, None)?;
            match next {
                [Some(one)] => found.push(one),
                [None] => break,
            }
        }
        Ok((file, found))
    }
}

/// IconToBitmap
fn icon_of(handler: &IAssocHandler) -> Option<Arc<RenderImage>> {
    let (mut path, mut at) = (PWSTR::null(), 0);
    // SAFETY: both places are there for the whole call.
    unsafe { handler.GetIconLocation(&mut path, &mut at).ok()? };
    let mut path = taken(path);
    if path.starts_with('@') {
        let mut buffer = [0u16; 4096];
        // SAFETY: Windows is told how long the buffer is.
        unsafe { SHLoadIndirectString(&HSTRING::from(&path), &mut buffer, None).ok()? };
        path = String::from_utf16_lossy(buffer.split(|ch| *ch == 0).next().unwrap_or_default());
    }
    let mut icon = HICON::default();
    // SAFETY: the same, and the icon is destroyed below.
    let found = unsafe { SHDefExtractIconW(&HSTRING::from(&path), at, 0, Some(&mut icon), None, ICON) };
    if found.is_err() || icon.is_invalid() {
        // Programs of the Store have pictures.
        let picture = image::open(&path).ok()?.resize_exact(ICON, ICON, image::imageops::FilterType::Triangle);
        let mut picture = picture.into_rgba8();
        picture.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
        return Some(opaque_bgra(picture));
    }
    drawn(icon).map(opaque_bgra)
}

/// The pixels of an icon, which is no more after that
fn drawn(icon: HICON) -> Option<RgbaImage> {
    let side = ICON as i32;
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: side,
        biHeight: -side, // from the top
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
    // SAFETY: the bitmap has four bytes for each pixel, Windows is done with it
    // after `GdiFlush`, and it is read before it is given back.
    let mut pixels = unsafe {
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let pixels = bitmap.ok().and_then(|bitmap| {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            let done = DrawIconEx(dc, 0, 0, icon, side, side, 0, None, DI_NORMAL).is_ok();
            let _ = GdiFlush();
            let pixels = done.then(|| std::slice::from_raw_parts(bits.cast::<u8>(), (ICON * ICON * 4) as usize).to_vec());
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            pixels
        });
        let _ = DestroyIcon(icon);
        pixels?
    };
    // Old icons have a mask instead of an alpha, and the others are
    // multiplied by theirs.
    // ponytail: what is black in an old icon is not seen; its mask would tell.
    let old = pixels.chunks(4).all(|pixel| pixel[3] == 0);
    for pixel in pixels.chunks_mut(4) {
        if old {
            pixel[3] = if pixel[..3] == [0; 3] { 0 } else { 255 };
        } else if pixel[3] > 0 {
            let alpha = pixel[3] as u32;
            pixel[..3].iter_mut().for_each(|part| *part = (*part as u32 * 255 / alpha).min(255) as u8);
        }
    }
    RgbaImage::from_raw(ICON, ICON, pixels)
}

/// The programs for a file by their names
fn programs(path: &Path) -> Vec<Program> {
    with_com(|| {
        let found = handlers(path).map_or_else(
            |error| {
                eprintln!("open with: {}", error.code());
                Vec::new()
            },
            |(_, found)| found,
        );
        let program = |handler: &IAssocHandler| {
            // SAFETY: plain questions.
            let (name, key) = unsafe { (taken(handler.GetUIName().ok()?), taken(handler.GetName().ok()?)) };
            (!name.is_empty()).then(|| Program { name, key, icon: icon_of(handler) })
        };
        let mut list: Vec<Program> = found.iter().filter_map(program).collect();
        list.sort_by_key(|program| program.name.to_lowercase());
        list
    })
}

/// Gives the file to a program. Nothing here waits for it.
fn start(path: PathBuf, key: String) {
    files::mark_if_came(&path);
    if hidden::on() {
        return;
    }
    std::thread::spawn(move || {
        with_com(|| {
            let begin = || {
                let (file, found) = handlers(&path)?;
                // SAFETY: plain calls.
                unsafe {
                    let same = |handler: &&IAssocHandler| handler.GetName().is_ok_and(|name| taken(name) == key);
                    let data: IDataObject = file.BindToHandler(None, &BHID_DataObject)?;
                    found.iter().find(same).map_or(Ok(()), |handler| handler.Invoke(&data))
                }
            };
            if let Err(error) = begin() {
                eprintln!("open with: {}", error.code());
            }
            // Some programs are only asked to begin, and the thread that asks
            // has to live and take its messages until they have.
            for _ in 0..200 {
                let mut message = MSG::default();
                // SAFETY: the messages of this thread alone.
                unsafe {
                    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&message);
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        })
    });
}

impl Rustgram {
    /// File::OpenWith: the menu of the programs for a file, or what Windows
    /// asks itself when it knows none.
    pub fn programs_ask(&mut self, path: PathBuf, at: Point<Pixels>, cx: &mut Context<Self>) {
        let file = path.clone();
        let found = cx.background_spawn(async move { programs(&file) });
        cx.spawn(async move |this, cx| {
            let list = found.await;
            let _ = this.update(cx, |this, cx| match list.is_empty() {
                _ if lock::on() => {}
                true => files::open_with(path),
                false => {
                    this.programs_shut(cx);
                    this.programs = Some(Programs { path, at, list });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// For `--demo`: made-up programs for no file. Windows is asked nothing.
    pub fn show_demo_programs(&mut self, cx: &mut Context<Self>) {
        let list = [("Notepad", [60, 130, 240]), ("Photos", [240, 150, 40]), ("Picture editor", [90, 180, 90])].map(
            |(name, [r, g, b])| {
                let look = RgbaImage::from_pixel(ICON, ICON, image::Rgba([b, g, r, 255]));
                let icon = Some(Arc::new(RenderImage::new(vec![image::Frame::new(look)])));
                Program { name: name.into(), key: String::new(), icon }
            },
        );
        self.programs = Some(Programs { path: PathBuf::new(), at: gpui::point(px(620.), px(260.)), list: list.into() });
        cx.notify();
    }

    /// Closes the menu. False if it was not open.
    pub fn programs_shut(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.programs.take() else { return false };
        for icon in menu.list.into_iter().filter_map(|program| program.icon) {
            cx.drop_image(icon, None);
        }
        cx.notify();
        true
    }

    pub fn programs_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.programs.as_ref()?;
        let item = |(at, program): (usize, &Program)| {
            let key = program.key.clone();
            menu_item(("program", at), "", program.name.clone(), scale)
                .children(program.icon.clone().map(|icon| img(icon).absolute().left(px(19.)).top(px(9.)).size(px(16.))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let path = this.programs.as_ref().map(|menu| menu.path.clone());
                    this.programs_shut(cx);
                    if let Some(path) = path {
                        start(path, key.clone());
                    }
                }))
        };
        let mut items: Vec<_> = menu.list.iter().enumerate().map(item).collect();
        let line = div().absolute().left_0().right_0().top(px(-6.)).h(px(1.)).bg(c("menuSeparatorFg"));
        let words = t("lng_wnd_choose_program_menu");
        let other = menu_item("program-other", "", words, scale).mt(px(11.)).child(line);
        items.push(other.on_click(cx.listener(|this, _, _, cx| {
            let path = this.programs.as_ref().map(|menu| menu.path.clone());
            this.programs_shut(cx);
            if let Some(path) = path {
                files::open_with(path);
            }
        })));
        Some(popup(menu.at, items, cx.listener(|this, _, _, cx| {
            this.programs_shut(cx);
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only asks Windows: nothing is opened, and nothing is changed.
    #[test]
    fn the_programs_for_a_file_have_names() {
        let path = std::env::temp_dir().join(format!("rustgram-programs-{}.txt", std::process::id()));
        std::fs::write(&path, "text").unwrap();
        let list = programs(&path);
        std::fs::remove_file(&path).unwrap();
        // A computer without any has the window of Windows instead of the menu.
        assert!(list.iter().all(|program| !program.name.is_empty() && !program.key.is_empty()));
        assert!(list.is_sorted_by_key(|program| program.name.to_lowercase()));
        assert!(programs(&path.with_extension("none")).is_empty());
    }
}
