//! Calls by link are sealed from end to end. TDLib has the keys and never gives
//! them away, while the library for calls would use keys of its own that nobody
//! else knows. So the two functions of the library that seal and open what is
//! sent are replaced by questions to the program, which passes them to TDLib.

use anyhow::{Result, ensure};
use base64::{Engine as _, prelude::BASE64_STANDARD as BASE64};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ffi::c_void,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{SyncSender, sync_channel},
    },
    time::Duration,
};
use windows::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};

/// Bytes as the library keeps them: where they are, how many, and for how many
/// there is room.
#[repr(C)]
struct Bytes {
    start: *mut u8,
    size: usize,
    room: usize,
}

unsafe extern "C" {
    /// The functions of the class that seals: the end of its life, then these two.
    #[link_name = "??_7Session@e2e@ntgcalls@@6B@"]
    static mut TABLE: [*const c_void; 3];
    #[link_name = "?encrypt@Session@e2e@ntgcalls@@UEAA?AV?$vector@EV?$allocator@E@__Cr@std@@@__Cr@std@@AEBV456@_K@Z"]
    fn their_seal();
    #[link_name = "?decrypt@Session@e2e@ntgcalls@@UEAA?AV?$vector@EV?$allocator@E@__Cr@std@@@__Cr@std@@_JAEBV456@@Z"]
    fn their_open();
    /// What the library frees has to come from here.
    #[link_name = "??2@YAPEAX_K@Z"]
    fn reserve(size: usize) -> *mut u8;
}

type Waiting = HashMap<u64, SyncSender<Option<Vec<u8>>>>;
static WAITING: Mutex<Option<Waiting>> = Mutex::new(None);
static NUMBER: AtomicU64 = AtomicU64::new(1);
/// Sound that is later than this is of no use.
const PATIENCE: Duration = Duration::from_millis(700);

/// Asks the program and waits; the threads of the library may be held up.
fn ask(mut question: Value) -> Option<Vec<u8>> {
    let number = NUMBER.fetch_add(1, Relaxed);
    question["number"] = json!(number);
    let (sender, answer) = sync_channel(1);
    let waiting = || WAITING.lock().unwrap_or_else(PoisonError::into_inner);
    waiting().get_or_insert_default().insert(number, sender);
    crate::calls::call_helper::say(json!({ "secret": question }));
    let answer = answer.recv_timeout(PATIENCE).ok().flatten();
    waiting().get_or_insert_default().remove(&number);
    answer
}

/// Takes an answer of the program; returns whether it was one.
pub fn answer(message: &Value) -> bool {
    let Some(number) = message["secret"].as_u64() else { return false };
    let data = message["data"].as_str().and_then(|data| BASE64.decode(data).ok());
    let mut waiting = WAITING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(to) = waiting.get_or_insert_default().remove(&number) {
        let _ = to.try_send(data);
    }
    true
}

/// SAFETY: `bytes` has to be one of the library, which stays as it is meanwhile.
unsafe fn read(bytes: *const Bytes) -> String {
    let bytes = unsafe { &*bytes };
    if bytes.start.is_null() || bytes.size == 0 {
        return String::new();
    }
    BASE64.encode(unsafe { std::slice::from_raw_parts(bytes.start, bytes.size) })
}

/// SAFETY: `to` has to be room for `Bytes`. Without data the frame is left out.
unsafe fn write(to: *mut Bytes, data: Option<Vec<u8>>) -> *mut Bytes {
    let data = data.unwrap_or_default();
    let mut bytes = Bytes { start: std::ptr::null_mut(), size: 0, room: 0 };
    if !data.is_empty() {
        unsafe {
            bytes.start = reserve(data.len());
            std::ptr::copy_nonoverlapping(data.as_ptr(), bytes.start, data.len());
        }
        (bytes.size, bytes.room) = (data.len(), data.len());
    }
    unsafe { to.write(bytes) };
    to
}

unsafe extern "C" fn seal(_: *mut c_void, to: *mut Bytes, data: *const Bytes, open: usize) -> *mut Bytes {
    unsafe { write(to, ask(json!({ "seal": read(data), "open": open }))) }
}

unsafe extern "C" fn open(_: *mut c_void, to: *mut Bytes, user: i64, data: *const Bytes) -> *mut Bytes {
    unsafe { write(to, ask(json!({ "from": user, "data": read(data) }))) }
}

/// From now on the program seals and opens. Has to come before the call.
pub fn take_over() -> Result<()> {
    // SAFETY: the table belongs to the library, which is not in use yet. It is
    // only changed if it looks exactly as expected.
    unsafe {
        let table = &raw mut TABLE;
        let ours = [seal as *const c_void, open as *const c_void];
        if [(*table)[1], (*table)[2]] == ours {
            return Ok(());
        }
        let theirs = [their_seal as *const c_void, their_open as *const c_void];
        ensure!([(*table)[1], (*table)[2]] == theirs, "another library for calls");
        let size = size_of::<[*const c_void; 3]>();
        let mut before = PAGE_PROTECTION_FLAGS::default();
        VirtualProtect(table.cast(), size, PAGE_READWRITE, &mut before)?;
        (*table)[1] = ours[0];
        (*table)[2] = ours[1];
        VirtualProtect(table.cast(), size, before, &mut before)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_can_be_taken_over() {
        take_over().unwrap();
        take_over().unwrap();
    }

    #[test]
    fn bytes_keep_their_shape() {
        let mut bytes = Bytes { start: std::ptr::null_mut(), size: 0, room: 0 };
        unsafe {
            assert_eq!(read(write(&mut bytes, Some(vec![1, 2, 3]))), "AQID");
            assert_eq!(read(write(&mut bytes, None)), "");
        }
    }

    #[test]
    fn late_answers_do_no_harm() {
        assert!(answer(&json!({ "secret": 123_456, "data": "AQ==" })));
        assert!(!answer(&json!({ "mute": true })));
    }
}
