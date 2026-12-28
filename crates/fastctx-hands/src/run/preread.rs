//! Read the complete source before reserving a job or executing any of it.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use fastctx_types::ipc::Failure;

/// The machine names written literally after `on` in `script`, each with
/// its line, for checking before anything runs.
pub fn machines_named(script: &str) -> Vec<(String, usize)> {
    super::heredoc::on_machines(script)
}

/// A script containing only literal `on` commands: the first machine named,
/// and the body when it is a single command, which then goes there whole.
/// No expansion, local filesystem access or local bash is involved in
/// recognizing it: the machine that runs what is sent checks it there.
pub fn on_only(script: &str) -> Result<(String, Option<String>), Failure> {
    super::heredoc::on_only(script)
}

/// How long bash may take to read a script through: one still reading then
/// is stuck, and is ended rather than hold the start of the command.
const CHECK_WITHIN: Duration = Duration::from_secs(30);

/// Checks source with the machine's own bash and checks here-document hazards.
/// No startup files or source commands are executed. This checks literal source,
/// not programs generated at runtime by `eval`, `source`, or another interpreter.
pub fn check(script: &str) -> Result<(), Failure> {
    if let Some(offset) = script.find('\0') {
        return Err(super::heredoc::refuse(
            script[..offset].bytes().filter(|&byte| byte == b'\n').count() + 1,
            "NUL bytes are not bash source; remove the NUL or encode the data outside the script",
        ));
    }
    let bash = super::shell::bash().map_err(|error| failure("could not locate bash", error))?;
    let mut syntax = Command::new(bash);
    syntax
        .args(["--noprofile", "--norc", "-n", "-O", "extglob", "-s"])
        // Imported options, functions and BASH_ENV must not affect a source check.
        .env_clear()
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // The parser uses pipes only; allocating a console would consume
        // desktop resources for every source check in a headless node.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        syntax.creation_flags(CREATE_NO_WINDOW);
    }
    let within = fastctx_platform::waits::within(CHECK_WITHIN);
    let _waiting = fastctx_platform::doing::waiting_outside("bash's syntax check", within);
    let mut child = syntax.spawn().map_err(|error| failure("could not start bash's syntax check", error))?;
    let mut input = child.stdin.take().expect("piped stdin");
    let (mut stdout, mut stderr) =
        (child.stdout.take().expect("piped stdout"), child.stderr.take().expect("piped stderr"));
    // Bash can report a syntax error before consuming all input. Drain its
    // diagnostics while feeding source so neither pipe can block the other.
    let (status, written, stdout, stderr) = std::thread::scope(|scope| {
        let writer = scope.spawn(move || input.write_all(script.as_bytes()));
        let out = scope.spawn(move || {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).map(|_| bytes)
        });
        let err = scope.spawn(move || {
            let mut bytes = Vec::new();
            stderr.read_to_end(&mut bytes).map(|_| bytes)
        });
        let status = ended_within(&mut child, within);
        let joined = |reading: std::thread::ScopedJoinHandle<'_, std::io::Result<Vec<u8>>>| {
            reading.join().expect("diagnostics reader panicked")
        };
        (status, writer.join().expect("source writer panicked"), joined(out), joined(err))
    });
    let collected = |error| failure("could not collect bash's syntax check", error);
    let status = status.map_err(collected)?;
    // What bash said must be read whole: a script is never passed on what
    // could not be read of its check.
    let output =
        std::process::Output { status, stdout: stdout.map_err(collected)?, stderr: stderr.map_err(collected)? };
    if !output.status.success() || !output.stderr.is_empty() || !output.stdout.is_empty() {
        let stderr = String::from_utf8(output.stderr)
            .map_err(|error| failure("bash returned non-UTF-8 syntax diagnostics", error))?;
        let stdout = String::from_utf8(output.stdout)
            .map_err(|error| failure("bash returned non-UTF-8 syntax output", error))?;
        if stderr.is_empty() && stdout.is_empty() {
            return Err(Failure::new(format!(
                "bash's syntax check ended without saying why ({}), so the script could not be checked; simplify nested expressions or split the script.",
                output.status,
            )));
        }
        return Err(Failure::new(format!(
            "bash could not read the whole script:\n{}",
            format!("{stderr}{stdout}").trim_end(),
        )));
    }
    written.map_err(|error| failure("could not send the complete script to bash", error))?;
    super::heredoc::check(script)
}

/// Waits for `child` to end, at most `within`: past it, it is ended, and
/// that is the error. Use a process wait where timer resolution would
/// otherwise add an entire scheduling tick to a short parse.
fn ended_within(child: &mut std::process::Child, within: Duration) -> std::io::Result<std::process::ExitStatus> {
    let (began, mut pause) = (Instant::now(), Duration::from_millis(1));
    #[cfg(windows)]
    if let Ok(Some(identity)) = fastctx_platform::identity_of(child.id()) {
        let _ = fastctx_platform::host_process::exited_within(&identity, within.saturating_sub(began.elapsed()));
    }
    loop {
        let looked = child.try_wait();
        if let Err(error) = looked {
            // Not left running behind the error: its pipes would hold the
            // readers of its output.
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        if let Ok(Some(status)) = looked {
            return Ok(status);
        }
        if began.elapsed() >= within {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("it did not finish within {} s", within.as_secs()),
            ));
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

fn failure(what: &str, error: impl std::fmt::Display) -> Failure {
    Failure::new(format!("{what}: {error}"))
}
