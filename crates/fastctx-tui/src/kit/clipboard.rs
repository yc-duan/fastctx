//! A picture on the clipboard of the computer this interface runs on, kept
//! as a PNG file to go with the words. Each system keeps its clipboard its
//! own way: on Windows the PNG a program put there, else the bitmap every
//! program puts; on a Mac what AppleScript gives as PNG; under Wayland and
//! X what `wl-paste` and `xclip` give. Reached over SSH, the clipboard is
//! on the user's own computer, out of reach from here.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What the clipboard gave.
pub enum Clipped {
    /// The picture, kept as this PNG file.
    Picture(PathBuf),
    /// It holds no picture.
    Nothing,
    /// Reached over SSH: the clipboard is on the user's own computer.
    Remote,
    /// It could not be read: why.
    Not(String),
}

/// A picture as the clipboard holds it. Each system's clipboard gives some
/// of these kinds; a script driving the interface may give any.
#[derive(Clone)]
#[cfg_attr(not(feature = "preview"), allow(dead_code))]
enum Held {
    Png(Vec<u8>),
    /// A device-independent bitmap: a BMP file without its file header.
    Dib(Vec<u8>),
    /// Another kind of picture the image library reads.
    Other(Vec<u8>),
}

/// How long a picture kept for words never sent is left.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// Whether `key` asks for the picture on the clipboard: Ctrl+V where the
/// terminal leaves that key to the program, Alt+V where it pastes with it
/// (Windows Terminal).
pub fn asks_picture(key: &KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char('v' | 'V')) && key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

/// The picture a script put on the clipboard; `Some(None)` where it put none.
#[cfg(feature = "preview")]
static HELD: std::sync::Mutex<Option<Option<Held>>> = std::sync::Mutex::new(None);

/// From now on the clipboard is this program's: a script driving the
/// interface puts the picture in `file` there (a bitmap where its name ends
/// in `.dib`), or none, and the user's clipboard is never read.
#[cfg(feature = "preview")]
pub fn hold(file: Option<&Path>) -> std::io::Result<()> {
    let held = match file {
        None => None,
        Some(file) => {
            let bytes = std::fs::read(file)?;
            Some(match file.extension().and_then(|kind| kind.to_str()) {
                Some("dib") => Held::Dib(bytes),
                Some("png") => Held::Png(bytes),
                _ => Held::Other(bytes),
            })
        }
    };
    *HELD.lock().expect("the clipboard held") = Some(held);
    Ok(())
}

/// Reads the clipboard and keeps the picture on it. It may start a program
/// and wait for it, so it is called away from the interface.
pub fn picture() -> Clipped {
    #[cfg(feature = "preview")]
    if let Some(held) = HELD.lock().expect("the clipboard held").clone() {
        return kept(Ok(held));
    }
    if super::outside::remote() {
        return Clipped::Remote;
    }
    kept(read())
}

/// Lets go of `path` where it is a picture kept from the clipboard, once it
/// went with the words.
pub fn forget(path: &Path) {
    if path.parent() == Some(kept_in().as_path()) {
        let _ = std::fs::remove_file(path);
    }
}

fn kept(read: Result<Option<Held>, String>) -> Clipped {
    match read.and_then(|held| held.map(png).transpose()) {
        Ok(None) => Clipped::Nothing,
        Ok(Some(png)) => match keep(&png) {
            Ok(path) => Clipped::Picture(path),
            Err(error) => Clipped::Not(error.to_string()),
        },
        Err(why) => Clipped::Not(why),
    }
}

/// Where pictures from the clipboard wait to go with the words.
fn kept_in() -> PathBuf {
    std::env::temp_dir().join("fastctx-clipboard")
}

/// Keeps `png` named for when it was taken; pictures left there more than
/// a day are let go.
fn keep(png: &[u8]) -> std::io::Result<PathBuf> {
    let place = kept_in();
    std::fs::create_dir_all(&place)?;
    for entry in std::fs::read_dir(&place)?.flatten() {
        let age = entry.metadata().and_then(|meta| meta.modified()).ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > KEPT_FOR) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let stamp = jiff::Zoned::now().strftime("%Y%m%d-%H%M%S").to_string();
    let mut count = 1;
    loop {
        let name = if count == 1 { format!("pasted-{stamp}.png") } else { format!("pasted-{stamp}-{count}.png") };
        let path = place.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(png)?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => count += 1,
            Err(error) => return Err(error),
        }
    }
}

/// The picture as PNG: one held as PNG as it was, up to its end; any other
/// made into one.
fn png(held: Held) -> Result<Vec<u8>, String> {
    let picture = match held {
        Held::Png(mut bytes) => match png_end(&bytes) {
            Some(end) => {
                bytes.truncate(end);
                return Ok(bytes);
            }
            None => image::load_from_memory_with_format(&bytes, image::ImageFormat::Png),
        },
        Held::Dib(bytes) => image::codecs::bmp::BmpDecoder::new_without_file_header(std::io::Cursor::new(bytes))
            .and_then(image::DynamicImage::from_decoder),
        Held::Other(bytes) => image::load_from_memory(&bytes),
    }
    .map_err(|error| error.to_string())?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).map_err(|error| error.to_string())?;
    Ok(out.into_inner())
}

/// Where a PNG ends: past its last chunk. A block the Windows clipboard
/// hands over may be longer than what was put in it. None where the bytes
/// are not a whole PNG's.
fn png_end(bytes: &[u8]) -> Option<usize> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if !bytes.starts_with(SIGNATURE) {
        return None;
    }
    let mut at = SIGNATURE.len();
    loop {
        let length = u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
        let kind = bytes.get(at + 4..at + 8)?;
        // Its length, kind and check around what it holds.
        let end = at.checked_add(12)?.checked_add(length)?;
        if end > bytes.len() {
            return None;
        }
        if kind == b"IEND" {
            return Some(end);
        }
        at = end;
    }
}

#[cfg(windows)]
fn read() -> Result<Option<Held>, String> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    /// A device-independent bitmap, which Windows makes of any bitmap put
    /// on the clipboard.
    const CF_DIB: u32 = 8;
    let png_name: Vec<u16> = "PNG".encode_utf16().chain([0]).collect();
    // SAFETY: the clipboard is closed on every path after it was opened. A
    // block it hands over stays its own and is only read, while locked, for
    // the size the block has.
    unsafe {
        let png = RegisterClipboardFormatW(png_name.as_ptr());
        // Another program may hold the clipboard for a moment.
        let mut tries = 0;
        while OpenClipboard(std::ptr::null_mut()) == 0 {
            tries += 1;
            if tries == 10 {
                return Err("the clipboard is held by another program".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let block = |format: u32| -> Option<Vec<u8>> {
            if format == 0 || IsClipboardFormatAvailable(format) == 0 {
                return None;
            }
            let handle = GetClipboardData(format);
            if handle.is_null() {
                return None;
            }
            let start = GlobalLock(handle).cast::<u8>();
            if start.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(start, GlobalSize(handle)).to_vec();
            GlobalUnlock(handle);
            Some(bytes)
        };
        let held = block(png).map(Held::Png).or_else(|| block(CF_DIB).map(Held::Dib));
        CloseClipboard();
        Ok(held)
    }
}

#[cfg(target_os = "macos")]
fn read() -> Result<Option<Held>, String> {
    // AppleScript writes the clipboard as PNG into a file it is given; where
    // the clipboard holds no picture, nothing is written.
    let file = std::env::temp_dir().join(format!("fastctx-clipboard-{}.png", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let path = file.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
    let open = format!("set kept to open for access POSIX file \"{path}\" with write permission");
    let lines = [open.as_str(), "try", "write (the clipboard as «class PNGf») to kept", "end try", "close access kept"];
    let args: Vec<&str> = lines.iter().flat_map(|line| ["-e", line]).collect();
    let ran = output("osascript", &args);
    let bytes = std::fs::read(&file).unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    ran?;
    Ok((!bytes.is_empty()).then_some(Held::Png(bytes)))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read() -> Result<Option<Held>, String> {
    // Each display server is asked through the program it has for it: what
    // kinds the clipboard holds, then the picture in the best of them.
    let (program, kinds, take): (&str, &[&str], &[&str]) = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-paste", &["--list-types"], &["--no-newline", "--type"])
    } else if std::env::var_os("DISPLAY").is_some() {
        (
            "xclip",
            &["-selection", "clipboard", "-target", "TARGETS", "-out"],
            &["-selection", "clipboard", "-out", "-target"],
        )
    } else {
        return Err("this computer has no clipboard to reach".into());
    };
    let Some(kinds) = output(program, kinds)? else { return Ok(None) };
    const READ: [&str; 5] = ["image/png", "image/jpeg", "image/webp", "image/gif", "image/bmp"];
    let listed = String::from_utf8_lossy(&kinds);
    let Some(kind) = READ.into_iter().find(|kind| listed.lines().any(|line| line.trim() == *kind)) else {
        return Ok(None);
    };
    let args: Vec<&str> = take.iter().copied().chain([kind]).collect();
    let bytes = output(program, &args)?.filter(|bytes| !bytes.is_empty());
    Ok(bytes.map(|bytes| if kind == "image/png" { Held::Png(bytes) } else { Held::Other(bytes) }))
}

#[cfg(not(any(windows, unix)))]
fn read() -> Result<Option<Held>, String> {
    Err("this computer has no clipboard to reach".into())
}

/// What `program` writes; none where it ends saying it has nothing.
/// Refused where it is not there, or gives no answer within five seconds.
#[cfg(unix)]
fn output(program: &str, args: &[&str]) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("{program} is not installed"))?;
    let mut out = child.stdout.take().ok_or_else(|| format!("{program} gave no output"))?;
    // Read beside the wait, so that a large picture never fills the pipe.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        out.read_to_end(&mut bytes).map(|_| bytes)
    });
    let began = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if began.elapsed() > Duration::from_secs(5) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} did not answer"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(error.to_string()),
        }
    };
    let bytes = reader.join().map_err(|_| format!("reading {program} failed"))?.map_err(|error| error.to_string())?;
    Ok(status.success().then_some(bytes))
}
