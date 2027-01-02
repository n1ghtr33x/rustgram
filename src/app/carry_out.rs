//! What the mouse pulls out of the window goes to the program that it is dropped
//! on: MainWindow::launchDrag. Windows has both the object with the data and the
//! source of the drag ready-made, so nothing of COM is written here.

use crate::app::{files, hidden};
use gpui::Window;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    mem::ManuallyDrop,
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    ptr::{copy_nonoverlapping, null_mut},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{GlobalFree, HWND, LPARAM},
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{CF_HDROP, CF_UNICODETEXT, CLIPBOARD_FORMAT, DROPEFFECT_COPY},
        },
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, VK_LBUTTON},
            Shell::{SHCreateDataObject, SHDoDragDrop},
            WindowsAndMessaging::{KillTimer, SendMessageW, SetTimer, WM_LBUTTONUP},
        },
    },
    core::{Error, Result},
};

/// What other programs get
pub enum Load {
    Files(Vec<PathBuf>),
    Words(String),
}

/// Which messages are carried: those with these numbers in a chat of an account
#[derive(Clone, Debug, Default, PartialEq)]
pub struct From {
    pub account: u32,
    pub chat: i64,
    pub ids: Rc<BTreeSet<i64>>,
}

thread_local! {
    /// The drag that is about to begin, its window, and what it carries
    static NEXT: RefCell<Option<(isize, Load, From)>> = const { RefCell::new(None) };
    /// What Windows carries now, and nothing once it has ended
    static OUT: RefCell<Option<From>> = const { RefCell::new(None) };
    static GESTURE: Cell<u32> = const { Cell::new(0) };
}

/// Whether what is held over a window has come from this program.
pub fn own() -> bool {
    OUT.with_borrow(Option::is_some)
}

/// The messages that are dropped on a window in which this chat is open. The
/// numbers mean nothing in another one.
pub fn dropped(account: u32, chat: Option<i64>) -> Option<Rc<BTreeSet<i64>>> {
    OUT.with_borrow(|out| out.as_ref().filter(|from| from.account == account && Some(from.chat) == chat).map(|from| from.ids.clone()))
}

/// The number of what the mouse does now. Who has to wait before a drag can
/// begin keeps it.
pub fn gesture() -> u32 {
    GESTURE.get()
}

/// A button goes down or comes up, or the user gives up: what has not begun yet
/// never will.
pub fn forget() {
    GESTURE.set(GESTURE.get().wrapping_add(1));
    NEXT.take();
}

/// Lets go of the mouse for Windows to carry `load` on, if it still does what
/// it did when `gesture` was asked. Files are copied and never moved, as they
/// belong to TDLib or to the user.
pub fn begin(window: &Window, load: Load, from: From, gesture: u32) {
    if gesture != GESTURE.get() {
        return;
    }
    if hidden::on() {
        // The pointer of the user must not get it, so this is all there is to see.
        let what = match &load {
            Load::Files(all) => format!("{} files", all.len()),
            Load::Words(text) => format!("{} letters", text.chars().count()),
        };
        return eprintln!("drag: {what}");
    }
    let Some(window) = hidden::handle(window) else { return };
    if let Load::Files(all) = &load {
        all.iter().for_each(|file| files::mark_if_came(file));
    }
    NEXT.set(Some((window, load, from)));
    // The drag has a loop of messages of its own. Inside of a task of GPUI no
    // other task would go on until its end, and a timer comes between them.
    // SAFETY: the function is there as long as the program, and is called in this thread.
    if unsafe { SetTimer(None, 0, 0, Some(carry)) } == 0 {
        NEXT.take();
    }
}

unsafe extern "system" fn carry(_: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: the timer is the one that has called, and it is of this thread.
    let _ = unsafe { KillTimer(None, timer) };
    let Some((window, load, from)) = NEXT.take() else { return };
    // SAFETY: this only asks. The button may be up by now, and a drag without
    // it would drop at once whatever is under the pointer.
    if unsafe { GetKeyState(VK_LBUTTON.0.into()) } >= 0 {
        return;
    }
    let object = match object(&load) {
        Ok(object) => object,
        Err(error) => return eprintln!("drag: {error}"),
    };
    let window = HWND(window as _);
    OUT.set(Some(from));
    // SAFETY: GPUI is not busy, as Windows has called this from its loop. That
    // the button comes up later goes to the other program, so the window hears
    // of it now and beside everything. The object lives until the drag is over,
    // and without a source of ours Windows takes its own. GPUI has begun OLE.
    let done = unsafe {
        SendMessageW(window, WM_LBUTTONUP, None, Some(LPARAM(-1)));
        SHDoDragDrop(Some(window), &object, None, DROPEFFECT_COPY)
    };
    OUT.take();
    if let Err(error) = done {
        eprintln!("drag: {error}");
    }
}

/// The format and the bytes that Windows wants for it
fn packed(load: &Load) -> (CLIPBOARD_FORMAT, Vec<u8>) {
    let (format, head, units): (_, Vec<u8>, Vec<u16>) = match load {
        // A line ends with two signs in the programs of Windows.
        Load::Words(text) => {
            let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
            (CF_UNICODETEXT, Vec::new(), text.encode_utf16().chain([0]).collect())
        }
        // DROPFILES: where the names begin, no place, and that they are wide.
        // Each name ends with a zero, and so does their list.
        Load::Files(files) => {
            let whole = |file: &PathBuf| std::path::absolute(file).unwrap_or_else(|_| file.clone());
            let names = files.iter().flat_map(|file| whole(file).as_os_str().encode_wide().chain([0]).collect::<Vec<_>>());
            (CF_HDROP, [20u32, 0, 0, 0, 1].map(u32::to_le_bytes).concat(), names.chain([0]).collect())
        }
    };
    (format, head.into_iter().chain(units.into_iter().flat_map(u16::to_le_bytes)).collect())
}

fn object(load: &Load) -> Result<IDataObject> {
    let (format, bytes) = packed(load);
    let tymed = TYMED_HGLOBAL.0 as u32;
    let format = FORMATETC { cfFormat: format.0, ptd: null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed };
    // SAFETY: the memory is as long as the bytes that are written to it while it
    // is locked. The object frees it once it has taken it, and until then it is
    // freed here.
    unsafe {
        let object: IDataObject = SHCreateDataObject(None, None, None::<&IDataObject>)?;
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let place = GlobalLock(memory);
        let given = if place.is_null() {
            Err(Error::from_thread())
        } else {
            copy_nonoverlapping(bytes.as_ptr(), place.cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            let medium = STGMEDIUM { tymed, u: STGMEDIUM_0 { hGlobal: memory }, pUnkForRelease: ManuallyDrop::new(None) };
            object.SetData(&format, &medium, true)
        };
        if let Err(error) = given {
            let _ = GlobalFree(Some(memory));
            return Err(error);
        }
        Ok(object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Ole::ReleaseStgMedium,
        },
        UI::Shell::{DragQueryFileW, HDROP},
    };

    /// What another program takes out of the object
    fn taken(load: &Load) -> Vec<String> {
        let (format, bytes) = packed(load);
        let wanted = FORMATETC {
            cfFormat: format.0,
            ptd: null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        // SAFETY: the object gives its own copy of the memory, which is read while
        // it is there, no further than it was written, and released after.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            let mut medium = object(load).unwrap().GetData(&wanted).unwrap();
            let memory = medium.u.hGlobal;
            let words = if format == CF_HDROP {
                let list = HDROP(memory.0);
                let name = |at| {
                    let mut name = [0; 300];
                    let len = DragQueryFileW(list, at, Some(&mut name)) as usize;
                    String::from_utf16(&name[..len]).unwrap()
                };
                (0..DragQueryFileW(list, u32::MAX, None)).map(name).collect()
            } else {
                let units = std::slice::from_raw_parts(GlobalLock(memory).cast::<u16>(), bytes.len() / 2);
                let text = String::from_utf16(units).unwrap();
                let _ = GlobalUnlock(memory);
                vec![text]
            };
            ReleaseStgMedium(&mut medium);
            words
        }
    }

    #[test]
    fn messages_come_back_only_to_their_own_chat() {
        assert!(!own() && dropped(1, Some(5)).is_none());
        let from = From { account: 1, chat: 5, ids: Rc::new([7, 8].into()) };
        OUT.set(Some(from.clone()));
        assert!(own());
        assert_eq!(dropped(1, Some(5)), Some(from.ids));
        assert_eq!([dropped(2, Some(5)), dropped(1, Some(6)), dropped(1, None)], [None, None, None]);
        // The next drag begins with nothing of this one.
        OUT.take();
        assert!(!own() && dropped(1, Some(5)).is_none());
    }

    #[test]
    fn what_has_not_begun_is_forgotten_with_its_gesture() {
        let before = gesture();
        NEXT.set(Some((0, Load::Words("a".into()), From::default())));
        forget();
        assert!(gesture() != before && NEXT.take().is_none());
    }

    #[test]
    fn other_programs_get_the_files_and_the_words() {
        let files = [r"Q:\made up\Отчёт.pdf", r"Q:\made up\photo 1.jpg"];
        assert_eq!(taken(&Load::Files(files.map(PathBuf::from).to_vec())), files);
        assert_eq!(taken(&Load::Words("Привет 👍\nвторая\r\nтретья".into())), ["Привет 👍\r\nвторая\r\nтретья\0"]);
    }
}
