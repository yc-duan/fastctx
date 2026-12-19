//! Signing an Antigravity login in from any device. The login's own
//! `agy acp --login`, started here in the login's environment, gives a link
//! to open in any browser and waits for the code the page shows once an
//! account is chosen there, or the address the browser landed on; the user
//! hands that back and it is written to the same process. The link carries
//! a PKCE challenge whose verifier only that process holds, so the code
//! signs nothing else in; it is not kept, logged or told again.
//!
//! Antigravity keeps the sign-in in the system's keyring, so it holds for
//! every Antigravity login of the same system user on the machine. Each
//! begin is an attempt of its own: a finish or a cancel names the attempt
//! it is for, and the latest begin of a login is the one that waits.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{BufRead as _, BufReader, PipeWriter, Read, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fastctx_hosts::acp::Conversation;
use fastctx_platform::Child;
use fastctx_platform::sync::Mutex;
use fastctx_types::AgentName;
use fastctx_types::ipc::Failure;
use fastctx_types::sign_in::{SignIn, SignInStep};
use tokio::sync::watch;

use crate::Node;

/// How long a sign-in waits for its code.
const WAITS: Duration = Duration::from_secs(10 * 60);
/// How long the program has to give its link.
const LINK_WITHIN: Duration = Duration::from_secs(30);
/// How long the program has to take the code and sign in. A program still
/// running then has its input closed, and `CLOSED_WITHIN` more.
const DONE_WITHIN: Duration = Duration::from_secs(60);
const CLOSED_WITHIN: Duration = Duration::from_secs(5);
/// How long what it said last may take to be read once it ended.
const DRAIN: Duration = Duration::from_secs(1);
/// How long a program that gave its link is watched for ending at once.
const SETTLE: Duration = Duration::from_millis(250);
/// The most a code may be: the address of the page landed on, at most.
const CODE_MOST: usize = 8 * 1024;
/// What is kept of what the program says, to tell how it ended: so many
/// lines, each read up to so many bytes, the rest of a longer one let go.
const LINES_KEPT: usize = 40;
const LINE_BYTES: u64 = 8 * 1024;
/// The end of the program's question for the code: what it says after the
/// code arrives continues that line.
const ASKED: &str = "press Enter:";

/// The attempts waiting for their code on this machine, one for a login.
#[derive(Default)]
pub(crate) struct SignIns {
    waiting: Mutex<Vec<Waiting>>,
    next: AtomicU64,
    /// One begin at a time: the later of two is the attempt that waits.
    beginning: tokio::sync::Mutex<()>,
}

struct Waiting {
    id: u64,
    attempt: String,
    dir: PathBuf,
    process: Arc<Child>,
    /// Taken by the finish that hands the code over.
    input: Option<PipeWriter>,
    said: watch::Receiver<Said>,
}

/// What the program has said, and how it ended.
#[derive(Clone, Default)]
struct Said {
    /// Its latest lines, each with how many it said before it.
    lines: VecDeque<(u64, String)>,
    count: u64,
    /// The first address its standard output gave.
    link: Option<String>,
    /// Its output streams still open.
    open: u8,
    ended: Option<Result<(), String>>,
}

/// Takes `step` of signing in `agent`'s login `dir` here.
pub(crate) async fn step(
    node: &Arc<Node>,
    agent: &AgentName,
    dir: PathBuf,
    step: SignInStep,
) -> Result<SignIn, Failure> {
    if agent.as_str() != super::HOST {
        return Err(Failure::not_run(format!("a {agent} login is signed in with its own program, on its machine")));
    }
    match step {
        SignInStep::Begin => begin(node, agent, dir).await,
        SignInStep::Finish { code, attempt } => finish(node, &dir, code.0, attempt.as_deref()).await,
        SignInStep::Cancel { attempt } => {
            cancel(node, &dir, attempt.as_deref());
            Ok(SignIn::Ended)
        }
    }
}

/// `failure`, or, where Antigravity turned a session down for not being
/// signed in, that the login `home` (its default one where none) is not.
pub(crate) fn or_signed_out(
    node: &Node,
    conversation: &Conversation,
    home: Option<&Path>,
    failure: Failure,
) -> Failure {
    if !conversation.signed_out() {
        return failure;
    }
    super::limits::invalidate(node);
    let dir = home.map(Path::to_path_buf).or_else(super::launch::default_login).unwrap_or_default();
    Failure::not_run(format!(
        "the Antigravity login {} on {} is not signed in: sign it in from its line on the agents page, then try again",
        dir.display(),
        node.machine()
    ))
}

async fn begin(node: &Arc<Node>, agent: &AgentName, dir: PathBuf) -> Result<SignIn, Failure> {
    // Only a login the machine knows, by the folder it knows it by: that
    // folder decides the home the program is looked for and started in.
    let dir = {
        let (node, agent) = (node.clone(), agent.clone());
        fastctx_platform::task::blocking(move || crate::logins::known_dir(&node, &agent, &dir)).await?
    };
    let signs = &node.antigravity.sign_ins;
    let _beginning = signs.beginning.lock().await;
    let (process, input, said) = {
        let (node, dir) = (node.clone(), dir.clone());
        fastctx_platform::task::blocking(move || start(&node, &dir)).await?
    };
    fastctx_platform::call_timing::recorded();
    // This attempt stands over one of the same login still waiting.
    cancel(node, &dir, None);
    let mut watching = said.clone();
    let _ =
        tokio::time::timeout(LINK_WITHIN, watching.wait_for(|said| said.link.is_some() || said.ended.is_some())).await;
    // One that ends right after its link gives no link to wait with.
    if said.borrow().link.is_some() {
        let _ = tokio::time::timeout(SETTLE, watching.wait_for(|said| said.ended.is_some())).await;
    }
    let (link, ended) = {
        let said = said.borrow();
        (said.link.clone(), said.ended.is_some())
    };
    let link = match link {
        Some(link) if !ended => link,
        _ => {
            let _ = process.kill();
            let _ = tokio::time::timeout(DRAIN, watching.wait_for(|said| said.open == 0)).await;
            let words = told(&said.borrow(), 0).map(|words| format!(": {words}")).unwrap_or_default();
            return Err(Failure::new(format!("Antigravity gave no sign-in link to wait with{words}")));
        }
    };
    let id = signs.next.fetch_add(1, Ordering::Relaxed);
    let attempt = attempt_name(id);
    signs.waiting.lock().push(Waiting { id, attempt: attempt.clone(), dir, process, input: Some(input), said });
    // An attempt nobody finishes ends; one being finished ends by its own
    // deadline.
    let ending = node.clone();
    fastctx_platform::task::spawn(async move {
        tokio::time::sleep(WAITS).await;
        if let Some(waiting) = take_where(&ending, |one| one.id == id && one.input.is_some()) {
            let _ = waiting.process.kill();
        }
    });
    Ok(SignIn::Waiting { url: link, minutes: (WAITS.as_secs() / 60) as u32, attempt })
}

async fn finish(node: &Arc<Node>, dir: &Path, code: String, attempt: Option<&str>) -> Result<SignIn, Failure> {
    let code = code.trim().to_string();
    if code.is_empty() || code.len() > CODE_MOST || code.contains(['\n', '\r']) {
        return Err(Failure::not_run("give the code the sign-in page shows, or the address of that page, on one line"));
    }
    // The attempt named, or the login's latest; it stays listed while the
    // code goes over, so that a cancel still ends it, and its input goes
    // with this finish.
    let listed = attempts(node, dir);
    let id = match attempt {
        Some(attempt) => listed.iter().find(|(_, named)| named == attempt).map(|(id, _)| *id),
        None => listed.iter().map(|(id, _)| *id).max(),
    };
    let Some(id) = id else {
        return Err(Failure::not_run(match listed.is_empty() {
            true => {
                format!(
                    "no sign-in of the Antigravity login {} waits on {}: begin it again",
                    dir.display(),
                    node.machine()
                )
            }
            false => "this sign-in was begun again since: finish it with the newer link's code".to_string(),
        }));
    };
    let taken = {
        let mut waiting = node.antigravity.sign_ins.waiting.lock();
        waiting
            .iter_mut()
            .find(|one| one.id == id)
            .map(|one| one.input.take().map(|input| (input, one.process.clone(), one.said.clone())))
    };
    let (mut input, process, said) = match taken {
        Some(Some(taken)) => taken,
        Some(None) => return Err(Failure::not_run("this sign-in is being finished already")),
        None => return Err(Failure::not_run("this sign-in ended meanwhile: begin it again")),
    };
    // All homes may share this system sign-in. Invalidate before handing
    // over the code and again after the process exits to fence late reads.
    super::limits::invalidate(node);
    let from = said.borrow().count;
    let line = format!("{code}\n");
    // One deadline for handing the code over and signing in with it.
    let deadline = tokio::time::Instant::now() + DONE_WITHIN;
    let writing = fastctx_platform::task::spawn_blocking(move || {
        input.write_all(line.as_bytes()).and_then(|()| input.flush()).map(|()| input)
    });
    let input = match tokio::time::timeout_at(deadline, writing).await {
        Ok(Ok(Ok(input))) => input,
        written => {
            let _ = process.kill();
            take_where(node, |one| one.id == id);
            let why = match written {
                Ok(Ok(Err(error))) => error.to_string(),
                Ok(Err(error)) => error.to_string(),
                _ => format!("it took no input within {} s", DONE_WITHIN.as_secs()),
            };
            return Err(Failure::new(format!("handing Antigravity the code: {why}")));
        }
    };
    fastctx_platform::call_timing::recorded();
    let mut watching = said.clone();
    if tokio::time::timeout_at(deadline, watching.wait_for(|said| said.ended.is_some())).await.is_err() {
        // One that reads on after the code ends with its input.
        drop(input);
        let _ = tokio::time::timeout(CLOSED_WITHIN, watching.wait_for(|said| said.ended.is_some())).await;
    }
    take_where(node, |one| one.id == id);
    let _ = process.kill();
    let _ = tokio::time::timeout(DRAIN, watching.wait_for(|said| said.open == 0)).await;
    let said = said.borrow().clone();
    super::limits::invalidate(node);
    let words = told(&said, from).map(|words| hidden(&words, &code));
    match said.ended {
        Some(Ok(())) => Ok(SignIn::Done { said: words.unwrap_or_else(|| "signed in".to_string()) }),
        Some(Err(status)) => Err(Failure::new(format!(
            "Antigravity did not sign in ({status}){}",
            words.map(|words| format!(": {words}")).unwrap_or_default()
        ))),
        None => Err(Failure::new(format!(
            "Antigravity did not finish signing in within {} s",
            (DONE_WITHIN + CLOSED_WITHIN).as_secs()
        ))),
    }
}

/// Ends the attempt of the login `dir` that waits, if one does and it is
/// `attempt` where one is named.
fn cancel(node: &Node, dir: &Path, attempt: Option<&str>) {
    while let Some(waiting) = take(node, dir, |one| attempt.is_none_or(|attempt| one.attempt == attempt)) {
        let _ = waiting.process.kill();
    }
}

/// A name for the attempt `id`, which no attempt of another start of the
/// node shares.
fn attempt_name(id: u64) -> String {
    let mut random = [0u8; 8];
    let _ = getrandom::fill(&mut random);
    format!("{id}-{}", random.iter().map(|byte| format!("{byte:02x}")).collect::<String>())
}

/// The attempts of the login `dir` that wait, each with its name, their
/// folders compared outside the table's lock.
fn attempts(node: &Node, dir: &Path) -> Vec<(u64, String)> {
    let listed: Vec<(u64, String, PathBuf)> = node
        .antigravity
        .sign_ins
        .waiting
        .lock()
        .iter()
        .map(|one| (one.id, one.attempt.clone(), one.dir.clone()))
        .collect();
    listed
        .into_iter()
        .filter(|(_, _, known)| crate::homes::same_dir(known, dir))
        .map(|(id, name, _)| (id, name))
        .collect()
}

/// Takes out an attempt of the login `dir` that `which` picks.
fn take(node: &Node, dir: &Path, which: impl Fn(&Waiting) -> bool) -> Option<Waiting> {
    let listed: Vec<(u64, PathBuf)> =
        node.antigravity.sign_ins.waiting.lock().iter().map(|one| (one.id, one.dir.clone())).collect();
    let ids: Vec<u64> =
        listed.into_iter().filter(|(_, known)| crate::homes::same_dir(known, dir)).map(|(id, _)| id).collect();
    take_where(node, |one| ids.contains(&one.id) && which(one))
}

fn take_where(node: &Node, which: impl Fn(&Waiting) -> bool) -> Option<Waiting> {
    let mut waiting = node.antigravity.sign_ins.waiting.lock();
    let at = waiting.iter().position(which)?;
    Some(waiting.swap_remove(at))
}

/// Starts the login's `agy acp --login`, its output read as it comes.
fn start(node: &Node, dir: &Path) -> Result<(Arc<Child>, PipeWriter, watch::Receiver<Said>), Failure> {
    let (program, env, user_home) = super::launch::for_login(node, dir)?;
    // The user signs in on the device they are on, with the link this
    // answers. Given no display here, the program opens no browser whose
    // window would end with it; on Windows one it opens runs in the
    // service's own session, unseen, and ends with it.
    #[cfg(target_os = "linux")]
    let env: Vec<_> = env.into_iter().filter(|(name, _)| name != "DISPLAY" && name != "WAYLAND_DISPLAY").collect();
    let mut args: Vec<&OsStr> = program.before.iter().map(OsStr::new).collect();
    args.extend([OsStr::new("acp"), OsStr::new("--login")]);
    node.log.line(format_args!("starting Antigravity {} to sign in {}", program.version, dir.display()));
    let mut child = Child::spawn(&program.path, &args, &user_home, &env)
        .map_err(|error| Failure::new(format!("starting {}: {error}", program.path.display())))?;
    let input = child.stdin.take().expect("piped at spawn");
    let streams: [(Box<dyn Read + Send>, bool); 2] = [
        (Box::new(child.stdout.take().expect("piped at spawn")), true),
        (Box::new(child.stderr.take().expect("piped at spawn")), false),
    ];
    let child = Arc::new(child);
    let (telling, said) = watch::channel(Said { open: 2, ..Said::default() });
    let telling = Arc::new(telling);
    let started = (|| {
        for (stream, links) in streams {
            let telling = telling.clone();
            std::thread::Builder::new()
                .name("Antigravity sign-in".into())
                .spawn(move || read(stream, links, &telling))?;
        }
        let (watched, telling) = (child.clone(), telling.clone());
        std::thread::Builder::new().name("Antigravity sign-in exit".into()).spawn(move || {
            let status = watched.wait();
            // Whatever it started goes with it.
            let _ = watched.kill();
            telling.send_modify(|said| {
                said.ended = Some(match status {
                    Ok(status) if status.success() => Ok(()),
                    Ok(status) => Err(status.to_string()),
                    Err(error) => Err(format!("its exit could not be watched: {error}")),
                });
            });
        })?;
        Ok::<_, std::io::Error>(())
    })();
    if let Err(error) = started {
        let _ = child.kill();
        return Err(Failure::new(format!("watching Antigravity sign in: {error}")));
    }
    Ok((child, input, said))
}

/// Reads what the program says on one of its streams, its standard output
/// (`links`) the one its link is taken from.
fn read(stream: Box<dyn Read + Send>, links: bool, telling: &watch::Sender<Said>) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        let Ok(read) = (&mut reader).take(LINE_BYTES).read_until(b'\n', &mut line) else { break };
        if read == 0 {
            break;
        }
        // The rest of a line longer than is read of it is let go.
        if line.last() != Some(&b'\n') && read as u64 == LINE_BYTES {
            let mut rest = Vec::new();
            loop {
                rest.clear();
                match (&mut reader).take(LINE_BYTES).read_until(b'\n', &mut rest) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if rest.last() == Some(&b'\n') => break,
                    Ok(_) => {}
                }
            }
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.rsplit_once(ASKED).map_or(&*text, |(_, after)| after).trim();
        if text.is_empty() {
            continue;
        }
        let link = links.then(|| link_in(text)).flatten();
        let text = text.to_string();
        telling.send_modify(|said| {
            if said.link.is_none() {
                said.link = link;
            }
            said.lines.push_back((said.count, text));
            said.count += 1;
            if said.lines.len() > LINES_KEPT {
                said.lines.pop_front();
            }
        });
    }
    telling.send_modify(|said| said.open = said.open.saturating_sub(1));
}

/// The address in a line the program said, where it gives one.
fn link_in(line: &str) -> Option<String> {
    let at = line.find("https://")?;
    line[at..].split_whitespace().next().map(str::to_string)
}

/// The last lines the program said from its `from`th on.
fn told(said: &Said, from: u64) -> Option<String> {
    let lines: Vec<&str> = said.lines.iter().filter(|(at, _)| *at >= from).map(|(_, line)| line.as_str()).collect();
    (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(4)..].join(" / "))
}

/// `words` with the code it was given left out: as given, and the code an
/// address carries, as carried and decoded.
fn hidden(words: &str, code: &str) -> String {
    let carried = code.split(['?', '&', '#']).find_map(|part| part.strip_prefix("code="));
    let decoded = carried.map(percent_decoded);
    let mut words = words.to_string();
    let secrets = [Some(code), carried, decoded.as_deref()];
    for secret in secrets.into_iter().flatten().filter(|secret| secret.len() >= 4) {
        words = words.replace(secret, "…");
    }
    words
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%').then(|| text.get(at + 1..at + 3)).flatten();
        match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
