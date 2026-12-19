//! Preserve volatile call evidence before controlled exits and stop signals.

use std::sync::{Arc, OnceLock};
static LOG: OnceLock<Arc<crate::log::Log>> = OnceLock::new();

pub(crate) fn start(log: Arc<crate::log::Log>) -> std::io::Result<()> {
    let _ = LOG.set(log);
    std::thread::Builder::new().name("node-stop-signals".into()).spawn(|| {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => runtime,
            Err(error) => {
                if let Some(log) = LOG.get() {
                    log.line(format_args!("starting stop signal listener: {error}"));
                }
                return;
            }
        };
        runtime.block_on(async {
            #[cfg(unix)]
            {
                use tokio::signal::unix::{SignalKind, signal};
                let (Ok(mut terminate), Ok(mut interrupt), Ok(mut hangup)) =
                    (signal(SignalKind::terminate()), signal(SignalKind::interrupt()), signal(SignalKind::hangup()))
                else {
                    if let Some(log) = LOG.get() {
                        log.line("could not listen for node stop signals");
                    }
                    return;
                };
                tokio::select! { _ = terminate.recv() => {}, _ = interrupt.recv() => {}, _ = hangup.recv() => {} }
            }
            #[cfg(windows)]
            {
                use tokio::signal::windows;
                let (Ok(mut close), Ok(mut shutdown), Ok(mut control)) =
                    (windows::ctrl_close(), windows::ctrl_shutdown(), windows::ctrl_c())
                else {
                    if let Some(log) = LOG.get() {
                        log.line("could not listen for node stop signals");
                    }
                    return;
                };
                tokio::select! { _ = close.recv() => {}, _ = shutdown.recv() => {}, _ = control.recv() => {} }
            }
            exit(0);
        });
    })?;
    Ok(())
}

/// Waits at most `within` for the node's log to reach its file, as before
/// the process ends without going through `with_reason`.
pub fn flush_log(within: std::time::Duration) {
    if let Some(log) = LOG.get() {
        log.flush(within);
    }
}

pub(crate) fn exit(code: i32) -> ! {
    with_reason(code, "the node is ending".into())
}

/// The final exit has no lock or I/O dependency. Diagnostics are attempted
/// only after an independent thread is committed to ending the process.
pub(crate) fn with_reason(code: i32, reason: String) -> ! {
    if std::thread::Builder::new()
        .name("node-final-exit".into())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            std::process::exit(code);
        })
        .is_err()
    {
        std::process::exit(code);
    }
    // A blocked disk can consume the entire grace period. Report the
    // reason to the service manager and queue it before any disk flush.
    if code != 0 {
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), "Fastctx: {reason}");
    }
    if let Some(log) = LOG.get() {
        log.line(&reason);
    }
    crate::checks::flush();
    if let Some(log) = LOG.get() {
        crate::intake::dump(log);
        // An ending forced by something gone wrong leaves the scene written
        // down (`specs/world-engine.md`, 量与告警).
        if code != 0 {
            fastctx_platform::scene::capture_now(&reason);
        }
        log.flush(std::time::Duration::from_millis(200));
    }
    std::process::exit(code)
}
