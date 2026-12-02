//! Lab-only kill points (plan 3-3): with `FASTCTX_LAB_DIE_AT` set to
//! `<point>[/<detail>][:<nth>]`, the process ends at once, with code
//! [`DIED`], the nth time (the first by default) it passes that point for
//! that detail (any detail when none is named): no destructors run and
//! nothing buffered is written, as when it is killed there. Unset, passing a
//! point costs one load.
//!
//! And lab-only faults (plan 3-6 five): with `FASTCTX_LAB_FAIL_AT` set the
//! same way, or a drill in the process having armed one (`arm_fault`), the
//! nth pass of a fault point gives an error instead of going on — a disk
//! full, a sync or a rename that failed — once. Unarmed, passing one costs
//! one load.
//!
//! And lab-only panics: with `FASTCTX_LAB_PANIC_AT` set the same way, or a
//! drill in the process having armed one (`arm_panic`), the nth pass of a
//! panic point panics, once, as a fault in the code there would: the holder
//! of a lock while it holds it (`crate::sync`, the point `held`, its detail
//! the name of the file that takes the lock). With `FASTCTX_LAB_PANIC_IN`
//! set too, only a process whose first argument it is takes the panic from
//! the environment: `node`, and not the commands and helpers a node starts
//! with its environment. Unarmed, passing one costs one load. The locks here
//! are the standard library's own: those of `crate::sync` pass a panic point
//! each time they are taken.
//!
//! And lab-only losses: with `FASTCTX_LAB_DROP_AT` set to `<point>:<every>`,
//! or several of them between commas, every `every`-th pass of such a drop
//! point is told to leave undone what it was to do, for a drill of what must
//! be found and done again though the asking for it was lost. Unset, passing
//! one costs one load.
//!
//! And lab-only delays: with `FASTCTX_LAB_SLOW_AT` set to
//! `<point>:<seconds>`, or several between commas, each pass of such a slow
//! point is told to take that long, as work there does on a slow machine or
//! a long record; with `FASTCTX_LAB_SLOW_WHILE` naming a file too, only while
//! that file is there. Unset, passing one costs one load.
//!
//! And lab-only events made often: with `FASTCTX_LAB_OFTEN_AT` set to
//! `<point>:<every>[*<times>]`, or several between commas, every `every`-th
//! pass of such a point is told to do, `times` times over (once by default),
//! what happens there only rarely, such as a stream's epoch renewed, for a
//! drill of what the rare event costs once it is common; with
//! `FASTCTX_LAB_OFTEN_WHILE` naming a file too, only while that file is there,
//! and passes made while it is not are not counted. Unset, passing one costs
//! one load.
//!
//! And lab-only seals: with `FASTCTX_LAB_SEAL_FROM` naming a file, the
//! conversations it names, one id a line, are to be sealed as an event of
//! Claude's safety classifier seals one, for a drill of what follows a seal
//! where no Claude Code login is. Unset, nothing is read.

// The lab's own record is the standard library's lock: the World's locks pass
// its panic points.
#![allow(clippy::disallowed_types)]

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// The code a process ended at a kill point exits with.
pub const DIED: u32 = 86;

struct At {
    point: String,
    detail: Option<String>,
    nth: u64,
    passed: AtomicU64,
}

fn at() -> Option<&'static At> {
    static AT: OnceLock<Option<At>> = OnceLock::new();
    AT.get_or_init(|| {
        let value = std::env::var("FASTCTX_LAB_DIE_AT").ok()?;
        let (named, nth) = match value.rsplit_once(':') {
            Some((named, nth)) => (named.to_string(), nth.parse::<u64>().ok()?),
            None => (value, 1),
        };
        let (point, detail) = match named.split_once('/') {
            Some((point, detail)) => (point.to_string(), Some(detail.to_string())),
            None => (named, None),
        };
        Some(At { point, detail, nth: nth.max(1), passed: AtomicU64::new(0) })
    })
    .as_ref()
}

/// Passes the kill point `point` for `detail` (a stream's name, say).
pub fn die_at(point: &str, detail: &str) {
    let Some(at) = at() else { return };
    if at.point != point || at.detail.as_deref().is_some_and(|wanted| wanted != detail) {
        return;
    }
    if at.passed.fetch_add(1, Ordering::SeqCst) + 1 >= at.nth {
        end();
    }
}

/// A fault armed at a point: given once, the nth time it is passed.
struct Fault {
    point: String,
    detail: Option<String>,
    nth: u64,
    passed: u64,
}

static FAULTS: Mutex<Vec<Fault>> = Mutex::new(Vec::new());
static ARMED: AtomicBool = AtomicBool::new(false);

fn from_environment() {
    static READ: OnceLock<()> = OnceLock::new();
    READ.get_or_init(|| {
        let Ok(value) = std::env::var("FASTCTX_LAB_FAIL_AT") else { return };
        let (named, nth) = match value.rsplit_once(':') {
            Some((named, nth)) => (named.to_string(), nth.parse::<u64>().unwrap_or(1)),
            None => (value, 1),
        };
        let (point, detail) = match named.split_once('/') {
            Some((point, detail)) => (point.to_string(), Some(detail.to_string())),
            None => (named, None),
        };
        arm_fault(&point, detail.as_deref(), nth);
    });
}

/// Arms a fault at `point` for `detail` (any, when none): the `nth` pass
/// from now gives an error, once.
pub fn arm_fault(point: &str, detail: Option<&str>, nth: u64) {
    let mut faults = FAULTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    faults.push(Fault { point: point.to_string(), detail: detail.map(str::to_string), nth: nth.max(1), passed: 0 });
    ARMED.store(true, Ordering::SeqCst);
}

/// Takes away every fault armed and not yet given.
pub fn disarm_faults() {
    FAULTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    ARMED.store(false, Ordering::SeqCst);
}

/// Passes the fault point `point` for `detail`: an error where a fault is
/// armed there and this is its pass. A point whose name begins `full-` fails
/// as a full disk does.
pub fn fail_at(point: &str, detail: &str) -> std::io::Result<()> {
    from_environment();
    if !ARMED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut faults = FAULTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(at) = faults
        .iter()
        .position(|fault| fault.point == point && fault.detail.as_deref().is_none_or(|wanted| wanted == detail))
    else {
        return Ok(());
    };
    faults[at].passed += 1;
    if faults[at].passed < faults[at].nth {
        return Ok(());
    }
    faults.remove(at);
    if faults.is_empty() {
        ARMED.store(false, Ordering::SeqCst);
    }
    let kind = if point.starts_with("full-") { std::io::ErrorKind::StorageFull } else { std::io::ErrorKind::Other };
    Err(std::io::Error::new(kind, format!("a lab fault at {point}")))
}

static PANICS: Mutex<Vec<Fault>> = Mutex::new(Vec::new());
/// Whether a panic is armed, or the environment is still to be read for one.
static PANICS_ARMED: AtomicU8 = AtomicU8::new(UNREAD);
const UNREAD: u8 = 0;
const NONE: u8 = 1;
const SOME: u8 = 2;

/// Arms a panic at `point` for `detail` (any, when none): the `nth` pass
/// from now panics, once.
pub fn arm_panic(point: &str, detail: Option<&str>, nth: u64) {
    let mut panics = PANICS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    panics.push(Fault { point: point.to_string(), detail: detail.map(str::to_string), nth: nth.max(1), passed: 0 });
    PANICS_ARMED.store(SOME, Ordering::SeqCst);
}

/// Takes away every panic armed and not yet met.
pub fn disarm_panics() {
    PANICS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    PANICS_ARMED.store(NONE, Ordering::SeqCst);
}

/// Passes the panic point `point`: panics where one is armed there and this
/// is its pass. `detail` is asked for only while a panic is armed.
pub fn panic_at(point: &str, detail: impl FnOnce() -> String) {
    match PANICS_ARMED.load(Ordering::Relaxed) {
        NONE => return,
        UNREAD => {
            static READ: OnceLock<()> = OnceLock::new();
            READ.get_or_init(|| {
                let here = std::env::var("FASTCTX_LAB_PANIC_IN")
                    .map_or(true, |role| std::env::args().nth(1).is_some_and(|first| first == role));
                let armed = std::env::var("FASTCTX_LAB_PANIC_AT").ok().filter(|_| here).map(|value| {
                    let (named, nth) = match value.rsplit_once(':') {
                        Some((named, nth)) => (named.to_string(), nth.parse::<u64>().unwrap_or(1)),
                        None => (value, 1),
                    };
                    match named.split_once('/') {
                        Some((point, detail)) => arm_panic(point, Some(detail), nth),
                        None => arm_panic(&named, None, nth),
                    }
                });
                if armed.is_none() {
                    let _ = PANICS_ARMED.compare_exchange(UNREAD, NONE, Ordering::SeqCst, Ordering::SeqCst);
                }
            });
            if PANICS_ARMED.load(Ordering::Relaxed) != SOME {
                return;
            }
        }
        _ => {}
    }
    let detail = detail();
    {
        let mut panics = PANICS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(at) = panics
            .iter()
            .position(|armed| armed.point == point && armed.detail.as_deref().is_none_or(|wanted| wanted == detail))
        else {
            return;
        };
        panics[at].passed += 1;
        if panics[at].passed < panics[at].nth {
            return;
        }
        panics.remove(at);
        if panics.is_empty() {
            PANICS_ARMED.store(NONE, Ordering::SeqCst);
        }
    }
    panic!("a lab panic at {point}/{detail}");
}

#[cfg(windows)]
fn end() -> ! {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    // SAFETY: ends this process; the pseudo handle needs no closing.
    unsafe { TerminateProcess(GetCurrentProcess(), DIED) };
    unreachable!("the process was terminated")
}

#[cfg(unix)]
fn end() -> ! {
    // SAFETY: ends this process without running anything of it.
    unsafe { libc::_exit(DIED as i32) }
}

/// Passes the drop point `point`: whether what was to be done here is left
/// undone this time.
pub fn drop_at(point: &str) -> bool {
    static ASKED: OnceLock<Vec<(String, u64, AtomicU64)>> = OnceLock::new();
    let asked = ASKED.get_or_init(|| {
        let value = std::env::var("FASTCTX_LAB_DROP_AT").unwrap_or_default();
        let one = |named: &str| {
            let (point, every) = named.rsplit_once(':')?;
            Some((point.to_string(), every.parse::<u64>().ok()?.max(1), AtomicU64::new(0)))
        };
        value.split(',').filter_map(one).collect()
    });
    asked
        .iter()
        .find(|(named, _, _)| named == point)
        .is_some_and(|(_, every, passed)| (passed.fetch_add(1, Ordering::Relaxed) + 1).is_multiple_of(*every))
}

/// Passes the point `point` where a drill may have the rare happen often:
/// how many times over it is to happen this time, none most times.
pub fn often_at(point: &str) -> u64 {
    struct Often {
        point: String,
        every: u64,
        times: u64,
        passed: AtomicU64,
    }
    static ASKED: OnceLock<Vec<Often>> = OnceLock::new();
    let asked = ASKED.get_or_init(|| {
        let value = std::env::var("FASTCTX_LAB_OFTEN_AT").unwrap_or_default();
        let one = |named: &str| {
            let (point, every) = named.rsplit_once(':')?;
            let (every, times) = every.split_once('*').unwrap_or((every, "1"));
            Some(Often {
                point: point.to_string(),
                every: every.parse::<u64>().ok()?.max(1),
                times: times.parse::<u64>().ok()?,
                passed: AtomicU64::new(0),
            })
        };
        value.split(',').filter_map(one).collect()
    });
    let Some(often) = asked.iter().find(|often| often.point == point) else { return 0 };
    if !often_still() {
        return 0;
    }
    if (often.passed.fetch_add(1, Ordering::Relaxed) + 1).is_multiple_of(often.every) { often.times } else { 0 }
}

/// Whether what a drill makes happen often is still to happen: the file
/// `FASTCTX_LAB_OFTEN_WHILE` names is there, where it names one. Asked
/// between the times over one pass of a point does it, so taking the file
/// away stops them.
pub fn often_still() -> bool {
    static WHILE: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    WHILE
        .get_or_init(|| std::env::var_os("FASTCTX_LAB_OFTEN_WHILE").map(std::path::PathBuf::from))
        .as_ref()
        .is_none_or(|flag| flag.exists())
}

/// The conversations a drill asks to be sealed, by id: one a line of the file
/// `FASTCTX_LAB_SEAL_FROM` names; none where it names none or that file is
/// not there.
pub fn seals_asked() -> Vec<String> {
    static FROM: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    let Some(path) = FROM.get_or_init(|| std::env::var_os("FASTCTX_LAB_SEAL_FROM").map(std::path::PathBuf::from))
    else {
        return Vec::new();
    };
    match crate::disk::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// How a drill asks the classifier's automatic pausing of logins to be set:
/// each line of the file `FASTCTX_LAB_AUTO_FROM` names a login's id, its
/// agent, its directory and `off` or `on`, apart by tabs; none where it names
/// none or that file is not there.
pub fn autos_asked() -> Vec<(String, String, std::path::PathBuf, bool)> {
    static FROM: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    let Some(path) = FROM.get_or_init(|| std::env::var_os("FASTCTX_LAB_AUTO_FROM").map(std::path::PathBuf::from))
    else {
        return Vec::new();
    };
    let Ok(bytes) = crate::disk::read(path) else { return Vec::new() };
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| {
            let mut parts = line.trim().split('\t');
            let (login, agent, dir, set) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            Some((login.to_string(), agent.to_string(), std::path::PathBuf::from(dir), set == "off"))
        })
        .collect()
}

/// Passes the slow point `point`: how long the work there is to take this
/// time, where a drill asks it to take long.
pub fn slow_at(point: &str) -> Option<std::time::Duration> {
    static ASKED: OnceLock<Vec<(String, std::time::Duration)>> = OnceLock::new();
    let asked = ASKED.get_or_init(|| {
        let value = std::env::var("FASTCTX_LAB_SLOW_AT").unwrap_or_default();
        let one = |named: &str| {
            let (point, seconds) = named.rsplit_once(':')?;
            Some((point.to_string(), std::time::Duration::try_from_secs_f64(seconds.parse::<f64>().ok()?).ok()?))
        };
        value.split(',').filter_map(one).collect()
    });
    static WHILE: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    let took = asked.iter().find(|(named, _)| named == point).map(|(_, took)| *took)?;
    match WHILE.get_or_init(|| std::env::var_os("FASTCTX_LAB_SLOW_WHILE").map(std::path::PathBuf::from)) {
        Some(flag) if !flag.exists() => None,
        _ => Some(took),
    }
}
