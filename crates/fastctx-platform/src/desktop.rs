//! Desktop liveness and a local emergency stop. Only the official desktop
//! plugin observes app contents and performs input.

use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    System::{Diagnostics::ToolHelp::*, RemoteDesktop::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    // SAFETY: the OS writes one session id on success.
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0 && id != 0).then_some(id)
}

/// Require the same unlocked, active console session on every operation.
/// A session-0 service or a stale desktop after switching users is not it.
pub fn unlocked() -> bool {
    let Some(id) = session(std::process::id()) else { return false };
    // SAFETY: no borrowed handle is retained.
    !unsafe { GetForegroundWindow() }.is_null() && console_unlocked(id)
}

/// This check can also run in the service's session, before starting a worker.
pub fn console_unlocked(id: u32) -> bool {
    let mut data = null_mut();
    let mut size = 0;
    // SAFETY: the query returns a WTS allocation, freed on every success.
    unsafe {
        if WTSGetActiveConsoleSessionId() != id
            || id == 0
            || WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, id, WTSSessionInfoEx, &mut data, &mut size) == 0
        {
            return false;
        }
        let result = if !data.is_null() && size as usize >= size_of::<WTSINFOEXW>() {
            let info = &*data.cast::<WTSINFOEXW>();
            info.Level == 1
                && info.Data.WTSInfoExLevel1.SessionId == id
                && info.Data.WTSInfoExLevel1.SessionState == WTSActive
                && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_UNLOCK as i32
        } else {
            false
        };
        WTSFreeMemory(data.cast());
        result
    }
}

pub fn running(name: &str) -> bool {
    session(std::process::id()).is_some_and(|id| running_in(name, id))
}

pub fn running_in(name: &str, id: u32) -> bool {
    // SAFETY: each entry starts with its size. No process handle is opened.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut result = false;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let end = entry.szExeFile.iter().position(|v| *v == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..end]).eq_ignore_ascii_case(name)
                && session(entry.th32ProcessID) == Some(id)
            {
                result = true;
                break;
            }
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
        result
    }
}

pub fn window_process(window: u64) -> Option<fastctx_types::ProcessIdentity> {
    let mut pid = 0;
    // SAFETY: checking the opaque handle never gives ownership of it.
    if unsafe { GetWindowThreadProcessId(window as _, &mut pid) } == 0
        || pid == 0
        || session(pid) != session(std::process::id())
    {
        return None;
    }
    crate::identity_of(pid).ok().flatten()
}

pub fn foreground(window: u64) -> bool {
    // SAFETY: a borrowed handle is compared, not dereferenced.
    unsafe { GetForegroundWindow() as usize as u64 == window }
}

pub fn last_input() -> Option<u32> {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: this receives only a timestamp, never the user's input.
    (unsafe { GetLastInputInfo(&mut last) } != 0).then_some(last.dwTime)
}

/// Must be held and polled by the registering thread, never a pool task.
pub struct Escape(std::marker::PhantomData<*const ()>);
impl Escape {
    pub fn register() -> Option<Self> {
        // SAFETY: register one fixed shortcut with the current thread.
        (unsafe { RegisterHotKey(null_mut(), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_F9.into()) } != 0)
            .then_some(Self(std::marker::PhantomData))
    }
    pub fn pressed(&self) -> bool {
        let mut message = MSG::default();
        // SAFETY: this thread owns the registration and message queue.
        unsafe { PeekMessageW(&mut message, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 }
    }
}
impl Drop for Escape {
    fn drop(&mut self) {
        // SAFETY: only the registering thread holds this non-Send guard.
        unsafe {
            UnregisterHotKey(null_mut(), 1);
        }
    }
}
