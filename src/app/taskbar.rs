//! What the button on the taskbar offers: the list of its right click, the
//! buttons of the player over its picture, and that picture without the chats
//! while the passcode is asked for. And the name by which Windows knows that
//! all of it belongs to one program.

use crate::{
    app::{counter, hidden, home, lock, outside, tray},
    kit::{lang::t, theme::c},
};
use gpui::{App, Rgba, Window};
use image::{RgbaImage, imageops};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use windows::{
    Win32::{
        Foundation::{HWND, PROPERTYKEY, RECT},
        Graphics::{
            Dwm::{
                DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP, DwmSetIconicLivePreviewBitmap,
                DwmSetIconicThumbnail, DwmSetWindowAttribute,
            },
            Gdi::{
                CreateDIBSection, DIB_RGB_COLORS, DeleteObject, GetMonitorInfoW, HBITMAP, MONITOR_DEFAULTTONEAREST,
                MONITORINFO, MonitorFromWindow,
            },
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
            IPersistFile, STGM_READWRITE, StructuredStorage::PROPVARIANT,
        },
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{
                Common::{IObjectArray, IObjectCollection},
                DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ITaskbarList3,
                PropertiesSystem::IPropertyStore,
                ShellLink, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBF_HIDDEN, THUMBBUTTON,
                TaskbarList,
            },
            WindowsAndMessaging::{
                DestroyIcon, GetWindowPlacement, HICON, IsZoomed, SM_CXSMICON, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
            },
        },
    },
    core::{GUID, HSTRING, Interface, Result},
};

/// PKEY_AppUserModel_ID and PKEY_Title
const ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9), pid: 2 };

/// What Windows calls the program: AppUserModelId::Id. A copy with a folder of
/// its own has a button, a list and notifications of its own.
pub fn name() -> &'static str {
    static NAME: LazyLock<String> = LazyLock::new(|| format!("Rustgram.Desktop{}", home::mark()));
    &NAME
}

/// Tells Windows who we are, before the first window is there, and lets the
/// shortcuts say the same. Made-up chats must not change Windows.
pub fn introduce(cx: &App) {
    if outside::is_demo() || hidden::on() {
        return;
    }
    cx.set_app_identity(name(), "Rustgram");
    if home::told().is_some() {
        // The shortcuts lead to the usual copy.
        return;
    }
    std::thread::spawn(|| {
        let Ok(exe) = std::env::current_exe() else { return };
        // SAFETY: COM is begun and ended on this thread, and nothing of it is left by then.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return;
            }
            for link in links() {
                if let Err(error) = name_link(&link, &exe) {
                    eprintln!("{}: {error}", link.display());
                }
            }
            CoUninitialize();
        }
    });
}

/// The shortcuts that may lead here: those on the taskbar and the one in the
/// Start menu
fn links() -> Vec<PathBuf> {
    let Some(own) = std::env::var_os("APPDATA").map(PathBuf::from) else { return Vec::new() };
    let pinned = std::fs::read_dir(own.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    let pinned = pinned.into_iter().flatten().flatten().map(|entry| entry.path());
    let links = pinned.chain([own.join(r"Microsoft\Windows\Start Menu\Programs\Rustgram.lnk")]);
    links.filter(|path| path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("lnk")) && path.is_file()).collect()
}

/// What a shortcut says in one of its fields
fn said(read: impl FnOnce(&mut [u16]) -> Result<()>) -> Result<String> {
    let mut text = [0u16; 2048];
    read(&mut text)?;
    Ok(String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default()))
}

/// CheckPinned: gives our name to a shortcut that starts this program and
/// says no name. Without it the window would get a second button beside the
/// one of the shortcut. Returns whether the shortcut has changed.
fn name_link(path: &Path, exe: &Path) -> Result<bool> {
    // SAFETY: COM calls with arguments that live longer than they run; COM is ready in this thread.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let (file, place): (IPersistFile, _) = (link.cast()?, HSTRING::from(path.as_os_str()));
        file.Load(&place, STGM_READWRITE)?;
        let to = said(|text| link.GetPath(text, std::ptr::null_mut(), 0))?;
        let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
        // One with words of its own may be for other chats.
        if !same(Path::new(&to), exe) || !said(|text| link.GetArguments(text))?.is_empty() {
            return Ok(false);
        }
        let store: IPropertyStore = link.cast()?;
        if !store.GetValue(&ID)?.is_empty() {
            return Ok(false);
        }
        store.SetValue(&ID, &PROPVARIANT::from(name()))?;
        store.Commit()?;
        file.Save(&place, true)?;
        Ok(true)
    }
}

/// The task «Quit»: what it starts, what it says and how it looks. The two
/// pictures are in assets/app/rustgram.rc.
fn quit_link(exe: &Path, dark: bool) -> Result<IShellLinkW> {
    // SAFETY: COM calls with arguments that live longer than they run; COM is ready in this thread.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        link.SetArguments(&HSTRING::from(home::words() + tray::QUIT))?;
        link.SetIconLocation(&HSTRING::from(exe.as_os_str()), if dark { -3 } else { -4 })?;
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&ID, &PROPVARIANT::from(name()))?;
        store.SetValue(&TITLE, &PROPVARIANT::from(t("own_tray_quit")))?;
        store.Commit()?;
        Ok(link)
    }
}

/// refreshCustomJumpList: the list of the right click on the button. COM has
/// to be ready in this thread.
pub fn show_list(looks: Option<bool>) -> Result<()> {
    let link = quit_link(&std::env::current_exe()?, looks != Some(false))?;
    // SAFETY: as above; the list is given up if it cannot be finished.
    unsafe {
        let list: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&HSTRING::from(name()))?;
        let mut most = 0;
        let _gone: IObjectArray = list.BeginList(&mut most)?;
        let add = || {
            let tasks: IObjectCollection = CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            tasks.AddObject(&link)?;
            list.AddUserTasks(&tasks)?;
            list.CommitList()
        };
        add().inspect_err(|_| _ = list.AbortList())
    }
}

/// What the player does, as its buttons show it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plays {
    pub paused: bool,
    /// Whether there is something before it and after it
    pub steps: [bool; 2],
}

static PLAYS: Mutex<Option<Plays>> = Mutex::new(None);
/// Windows has made the button of the window anew, and it has nothing yet.
static MADE: AtomicBool = AtomicBool::new(false);

pub fn tell(plays: Option<Plays>) {
    if std::mem::replace(&mut *PLAYS.lock().unwrap(), plays) != plays {
        tray::post(tray::REFRESH);
    }
}

pub fn button_made() {
    MADE.store(true, Relaxed);
    tray::post(tray::REFRESH);
}

/// FillButton of windows_taskbar_buttons.cpp. They are only there while
/// something plays.
fn buttons(plays: Option<Plays>, icons: [HICON; 4]) -> [THUMBBUTTON; 3] {
    let Plays { paused, steps } = plays.unwrap_or(Plays { paused: true, steps: [false; 2] });
    let [previous, play, pause, next] = icons;
    let middle = if paused { (play, "lng_mac_menu_player_resume") } else { (pause, "lng_mac_menu_player_pause") };
    let rows = [
        (previous, "lng_mac_menu_player_previous", steps[0]),
        (middle.0, middle.1, true),
        (next, "lng_mac_menu_player_next", steps[1]),
    ];
    let mut number = 0;
    rows.map(|(icon, words, enabled)| {
        number += 1;
        let mut button = THUMBBUTTON {
            dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
            iId: number,
            hIcon: icon,
            dwFlags: match (plays, enabled) {
                (None, _) => THBF_HIDDEN,
                (_, true) => THBF_ENABLED,
                (_, false) => THBF_DISABLED,
            },
            ..Default::default()
        };
        tray::put(&mut button.szTip, t(words));
        button
    })
}

/// What the button with this number does
pub fn command(number: u16) -> Option<crate::app::keys::Command> {
    use crate::app::keys::Command;
    Some(match number {
        1 => Command::MediaPrevious,
        2 => Command::MediaPlayPause,
        3 => Command::MediaNext,
        _ => return None,
    })
}

/// For which taskbar the pictures of the buttons are drawn: whether it is
/// dark, and their size
type Look = (Option<bool>, i32);

#[derive(Default)]
struct Shown {
    added: bool,
    plays: Option<Plays>,
    icons: Option<([HICON; 4], Look)>,
}

/// TaskbarButtons::apply: shows the buttons as the player is now. Only the
/// thread of the icon near the clock calls it, and COM is ready there.
pub fn show_buttons(window: HWND) -> Result<()> {
    thread_local! {
        static SHOWN: RefCell<Shown> = RefCell::default();
    }
    let plays = *PLAYS.lock().unwrap();
    SHOWN.with_borrow_mut(|shown| {
        if MADE.swap(false, Relaxed) {
            (shown.added, shown.plays) = (false, None);
        }
        // SAFETY: a plain question about a window, which may be gone.
        let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(window).max(96)) };
        let look = (counter::dark_taskbar(), side);
        let redrawn = shown.icons.as_ref().is_some_and(|(_, old)| *old != look);
        // Until something plays there is nothing to add.
        if plays == shown.plays && !(redrawn && shown.added) || plays.is_none() && !shown.added {
            return Ok(());
        }
        // SAFETY: COM is ready in this thread. The icons live until others take their place.
        unsafe {
            // What may fail goes first: the old icons are taken out only to be destroyed.
            let taskbar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
            taskbar.HrInit()?;
            let old = if redrawn { shown.icons.take() } else { None };
            let (icons, _) = shown.icons.get_or_insert_with(|| {
                let names = ["player_player_backward@3x", "player_player_play@3x", "player_player_pause@3x", "player_player_forward@3x"];
                (names.map(|name| counter::mask_icon(name, side, look.0).unwrap_or_default()), look)
            });
            let buttons = buttons(plays, *icons);
            let done = match shown.added {
                true => taskbar.ThumbBarUpdateButtons(window, &buttons),
                false => taskbar.ThumbBarAddButtons(window, &buttons),
            };
            for icon in old.into_iter().flat_map(|(icons, _)| icons) {
                let _ = DestroyIcon(icon);
            }
            // The button may not be there yet, and then the next change tries again.
            if done.is_ok() {
                (shown.added, shown.plays) = (true, plays);
            }
            done
        }
    })
}

/// setupPreviewPasscodeLock: the button shows a picture of ours instead of
/// the window while the passcode is asked for.
pub fn cover(window: &Window) {
    static COVERED: AtomicBool = AtomicBool::new(false);
    let covered = lock::on();
    let Some(handle) = hidden::handle(window).filter(|_| !hidden::on()) else { return };
    if COVERED.swap(covered, Relaxed) == covered {
        return;
    }
    let window = HWND(handle as *mut _);
    let yes = windows::core::BOOL::from(covered);
    for what in [DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP] {
        // SAFETY: the size is that of the value; a window that is gone is an error.
        let _ = unsafe { DwmSetWindowAttribute(window, what, (&raw const yes).cast(), size_of_val(&yes) as u32) };
    }
}

/// PrepareLogoPreview: the logo in the middle of the colour of the window,
/// with the corners cut by `radius`
fn cover_picture(width: u32, height: u32, radius: f32) -> RgbaImage {
    let Rgba { r, g, b, .. } = c("windowBg").into();
    let ground = [r, g, b].map(|part| (part * 255.).round() as u8);
    let mut picture = RgbaImage::from_pixel(width, height, image::Rgba([ground[0], ground[1], ground[2], 255]));
    let logo = image::load_from_memory(include_bytes!("../../assets/app/rustgram.png"));
    if let Ok(logo) = logo.map(|logo| logo.into_rgba8()) {
        let skip = width / 8;
        let side = (width - skip).min(height.saturating_sub(skip)).min(logo.width()).max(1);
        let logo = imageops::resize(&logo, side, side, imageops::FilterType::Triangle);
        let middle = |whole: u32| (i64::from(whole) - i64::from(side)) / 2;
        imageops::overlay(&mut picture, &logo, middle(width), middle(height));
    }
    let edge = radius.ceil() as u32;
    for (x, y, pixel) in picture.enumerate_pixels_mut().filter(|_| radius > 0.) {
        if (x < edge || x + edge >= width) && (y < edge || y + edge >= height) {
            let place = [0., 0., width as f32, height as f32];
            let share = counter::inside(x as f32 + 0.5, y as f32 + 0.5, place, radius);
            // Windows wants the colours times how opaque they are.
            pixel.0 = pixel.0.map(|part| (f32::from(part) * share).round() as u8);
        }
    }
    picture
}

/// The same for Windows. Whoever asks for it deletes it.
fn bitmap(picture: RgbaImage) -> Option<HBITMAP> {
    let info = counter::header(picture.width() as i32, picture.height() as i32);
    let mut bits = std::ptr::null_mut();
    // SAFETY: the picture has four bytes for each pixel, and so has the bitmap
    // of the same size that Windows makes.
    unsafe {
        let made = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(made.into());
            return None;
        }
        let to = std::slice::from_raw_parts_mut(bits as *mut u8, picture.len());
        for (to, from) in to.as_chunks_mut().0.iter_mut().zip(picture.pixels()) {
            let [r, g, b, a] = from.0;
            *to = [b, g, r, a];
        }
        Some(made)
    }
}

/// How large the window is when it is not minimized, and whether it has the
/// whole screen: DetectRealSize
fn real_size(window: HWND) -> Option<(u32, u32, bool)> {
    let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: the structures say how large they are.
    let (RECT { left, top, right, bottom }, whole) = unsafe {
        GetWindowPlacement(window, &mut place).ok()?;
        if place.flags.contains(WPF_RESTORETOMAXIMIZED) || IsZoomed(window).as_bool() {
            let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut about).ok().ok()?;
            (about.rcWork, true)
        } else {
            (place.rcNormalPosition, false)
        }
    };
    let side = |from: i32, to: i32| u32::try_from(to - from).ok().filter(|side| (1..16_384).contains(side));
    Some((side(left, right)?, side(top, bottom)?, whole))
}

/// Windows wants the picture of a covered window. `size` is the largest that
/// fits the button; without it the picture stands for the window itself.
/// Returns whether Windows has got it.
pub fn give_cover(window: HWND, size: Option<(u32, u32)>) -> bool {
    let picture = match size {
        Some((width, height)) if width > 0 && height > 0 => cover_picture(width, height, 0.),
        Some(_) => return false,
        None => match real_size(window) {
            Some((width, height, whole)) => cover_picture(width, height, if whole { 0. } else { 8. }),
            None => return false,
        },
    };
    let Some(bitmap) = bitmap(picture) else { return false };
    // SAFETY: Windows has its own copy of the bitmap after the call.
    unsafe {
        let done = match size {
            Some(_) => DwmSetIconicThumbnail(window, bitmap, 0),
            None => DwmSetIconicLivePreviewBitmap(window, bitmap, None, 0),
        };
        let _ = DeleteObject(bitmap.into());
        done.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::{System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::{IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW}},
        core::PCWSTR,
    };

    fn com() {
        // SAFETY: the test ends with its thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
    }

    #[test]
    fn the_task_quits_this_program() {
        com();
        let exe = std::env::current_exe().unwrap();
        let link = quit_link(&exe, true).unwrap();
        // SAFETY: plain questions to the link that was made here.
        unsafe {
            assert_eq!(said(|text| link.GetArguments(text)).unwrap(), "--quit");
            assert_eq!(said(|text| link.GetPath(text, std::ptr::null_mut(), 0)).unwrap(), exe.to_string_lossy());
            let store: IPropertyStore = link.cast().unwrap();
            assert_eq!(store.GetValue(&ID).unwrap().to_string(), name());
            assert_eq!(store.GetValue(&TITLE).unwrap().to_string(), t("own_tray_quit"));
        }
    }

    #[test]
    fn the_pictures_of_the_task_are_in_the_program() {
        for (number, side) in [(3, 16), (3, 48), (4, 16), (4, 32)] {
            // SAFETY: the number stands for a name; the icon is destroyed here.
            unsafe {
                let here = Some(GetModuleHandleW(None).unwrap().into());
                let icon = LoadImageW(here, PCWSTR(number as _), IMAGE_ICON, side, side, LR_DEFAULTCOLOR);
                DestroyIcon(HICON(icon.unwrap().0)).unwrap();
            }
        }
    }

    /// The shortcuts are in a folder of the test.
    #[test]
    fn only_a_shortcut_of_ours_gets_the_name() {
        com();
        let folder = std::env::temp_dir().join(format!("rustgram-links-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = std::env::current_exe().unwrap();
        let other = folder.join("other.exe");
        std::fs::write(&other, "").unwrap();
        let make = |file: &str, to: &Path, words: &str| {
            let path = folder.join(file);
            // SAFETY: as in `name_link`.
            unsafe {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                link.SetPath(&HSTRING::from(to.as_os_str())).unwrap();
                link.SetArguments(&HSTRING::from(words)).unwrap();
                link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(path.as_os_str()), true).unwrap();
            }
            path
        };
        let ours = make("ours.lnk", &exe, "");
        assert!(name_link(&ours, &exe).unwrap());
        // It has the name now, and is left alone.
        assert!(!name_link(&ours, &exe).unwrap());
        assert!(!name_link(&make("words.lnk", &exe, "-workdir D:\\other"), &exe).unwrap());
        assert!(!name_link(&make("other.lnk", &other, ""), &exe).unwrap());
        assert!(name_link(&folder.join("none.lnk"), &exe).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_buttons_follow_the_player() {
        let flags = |plays| buttons(plays, [HICON::default(); 4]).map(|button| button.dwFlags);
        assert_eq!(flags(None), [THBF_HIDDEN; 3]);
        let plays = Plays { paused: false, steps: [false, true] };
        assert_eq!(flags(Some(plays)), [THBF_DISABLED, THBF_ENABLED, THBF_ENABLED]);
        let words = |plays| {
            let button = buttons(Some(plays), [HICON::default(); 4])[1];
            (button.iId, String::from_utf16_lossy(&button.szTip).trim_end_matches('\0').to_string())
        };
        assert_eq!(words(plays), (2, t("lng_mac_menu_player_pause").into()));
        assert_eq!(words(Plays { paused: true, ..plays }), (2, t("lng_mac_menu_player_resume").into()));
        assert!(command(0).is_none() && command(2).is_some() && command(4).is_none());
    }

    #[test]
    fn the_cover_has_the_logo_and_nothing_else() {
        let picture = cover_picture(300, 200, 0.);
        let ground = *picture.get_pixel(0, 0);
        assert_eq!(ground.0[3], 255);
        assert!(picture.get_pixel(299, 199) == &ground && picture.get_pixel(150, 100) != &ground);
        // The corners of the window are round.
        let round = cover_picture(300, 200, 8.);
        assert_eq!((round.get_pixel(0, 0).0, round.get_pixel(150, 0)), ([0; 4], &ground));
        let made = bitmap(picture).unwrap();
        // SAFETY: the bitmap was made here.
        assert!(unsafe { DeleteObject(made.into()) }.as_bool());
        // A picture may be wanted that is hardly there.
        assert_eq!(cover_picture(3, 1, 0.).dimensions(), (3, 1));
    }
}
