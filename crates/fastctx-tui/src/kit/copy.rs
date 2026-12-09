//! Words put on the clipboard. On the computer the user sits at, its own
//! clipboard takes them. Reached over SSH there is no clipboard of the
//! user's here: the words are handed to the terminal (OSC 52), which puts
//! them on its own where it will. A terminal never answers whether it did,
//! so that way is told apart from the one that is known to have worked.

use std::io::{IsTerminal, Write};

/// How words went to a clipboard.
pub enum Copied {
    /// On this computer's clipboard.
    Here,
    /// Handed to the terminal, which may have taken them.
    Terminal,
    /// Neither way was there: why.
    Not(String),
}

/// What a script copied, kept here in place of the user's clipboard.
#[cfg(feature = "preview")]
static HELD: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// From now on what is copied is kept by this program and reaches no
/// clipboard: a script driving the interface leaves the user's alone.
#[cfg(feature = "preview")]
pub fn hold() {
    *HELD.lock().expect("the words copied") = Some(String::new());
}

/// What was last copied since `hold`.
#[cfg(feature = "preview")]
pub fn held() -> Option<String> {
    HELD.lock().expect("the words copied").clone()
}

/// Puts `text` on the clipboard.
pub fn copy(text: &str) -> Copied {
    #[cfg(feature = "preview")]
    if let Some(held) = HELD.lock().expect("the words copied").as_mut() {
        *held = text.to_string();
        return Copied::Here;
    }
    let remote = ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"].iter().any(|name| std::env::var_os(name).is_some());
    let mut why = None;
    if !remote {
        match here(text) {
            Ok(()) => return Copied::Here,
            Err(error) => why = Some(error),
        }
    }
    let mut out = std::io::stdout();
    if !out.is_terminal() {
        return Copied::Not(why.unwrap_or_else(|| "there is no terminal to hand the words to".into()));
    }
    // The terminal takes the words as base64 between these marks.
    let sequence = format!("\x1b]52;c;{}\x07", base64(text.as_bytes()));
    match out.write_all(sequence.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => Copied::Terminal,
        Err(error) => Copied::Not(error.to_string()),
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(LETTERS[(n >> 18) as usize & 63] as char);
        out.push(LETTERS[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { LETTERS[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { LETTERS[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(windows)]
fn here(text: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    /// Text as UTF-16, ended by a zero.
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the block is allocated for the exact length written into it
    // and unlocked before it is handed over; the clipboard owns it once
    // `SetClipboardData` takes it, and it is freed here only where that
    // failed. The clipboard is closed on every path after it was opened.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("the clipboard is held by another program".into());
        }
        EmptyClipboard();
        let block = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if block.is_null() {
            CloseClipboard();
            return Err("no memory for the clipboard".into());
        }
        let target = GlobalLock(block).cast::<u16>();
        if target.is_null() {
            GlobalFree(block);
            CloseClipboard();
            return Err("no memory for the clipboard".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
        GlobalUnlock(block);
        let taken = SetClipboardData(CF_UNICODETEXT, block.cast());
        if taken.is_null() {
            GlobalFree(block);
        }
        CloseClipboard();
        if taken.is_null() { Err("the clipboard did not take the words".into()) } else { Ok(()) }
    }
}

#[cfg(not(windows))]
fn here(text: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};
    // The clipboard is reached through the program each desktop has for it.
    let programs: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        &[("wl-copy", &[])]
    } else if std::env::var_os("DISPLAY").is_some() {
        &[("xclip", &["-selection", "clipboard"]), ("xsel", &["--clipboard", "--input"])]
    } else {
        &[]
    };
    for (program, args) in programs {
        let Ok(mut child) =
            Command::new(program).args(*args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        else {
            continue;
        };
        let wrote = child.stdin.take().map(|mut stdin| stdin.write_all(text.as_bytes()));
        if matches!(wrote, Some(Ok(()))) && child.wait().is_ok_and(|status| status.success()) {
            return Ok(());
        }
    }
    Err("this computer has no clipboard to reach".into())
}
