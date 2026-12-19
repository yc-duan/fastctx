//! A reusable read-only connection for asking a source computer for
//! authorized streams. Desktop nodes and embedded readers share the same
//! framing, per-request permits, cancellation and idle limits.

use crate::data::Stream;
use crate::link::{Feed, Link};
use fastctx_platform::sync::Mutex;
use fastctx_types::access::Purpose;
use fastctx_types::asset_lines::{FRAME_BYTES, RUN_BYTES};
use fastctx_types::asset_peers::{Ask, Head, Told};
use fastctx_types::assets::{self as wire, APART_FRAME_BYTES};
use fastctx_types::remote::RemoteCall;
use fastctx_types::{AccountName, MachineName};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// How long a line to a machine nothing is asked on is kept open.
const KEPT_FOR: Duration = Duration::from_secs(45);
/// How often an exchange under way is looked at for whether it still moves.
const LOOKED_AT_EVERY: Duration = Duration::from_secs(5);
/// What a machine that gives as much as it gives at once answers.
const BUSY: &str = "it gives as much as it gives at once";
/// What a machine's refusal of one ask begins: the machine itself answers.
pub const REFUSED: &str = "it refused: ";

/// An account logged in here that may ask `to` of the conversations it
/// reads there.
fn speaker(link: &Link, to: &MachineName) -> Option<AccountName> {
    let view = link.view();
    let me = view.me.clone();
    let logins: Vec<AccountName> = view.me().map(|member| member.logins.iter().cloned().collect()).unwrap_or_default();
    logins.into_iter().find(|account| view.admits(&me, account, to, Purpose::Agents).is_ok())
}

/// A line to a machine: the data connection of a call it answers
/// (`RemoteCall::Assets`), one exchange on it at a time.
pub struct Line {
    jobs: mpsc::Sender<Job>,
    /// Why the line ended, once it did: the hub's or the far machine's word.
    ended: tokio::sync::watch::Receiver<Option<String>>,
}

/// What the hub says of a background transfer it has no room for now
/// (`fastctx_hub::data::pace::BUSY`): asked again in a later pass.
pub const HUB_BUSY: &str = "busy with background sync";

/// Whether `line` ended for the hub having no room for it now, as it says
/// within a moment of the exchange failing.
pub async fn hub_busy(line: &mut Line) -> bool {
    let said = tokio::time::timeout(Duration::from_secs(2), line.ended.wait_for(Option::is_some)).await;
    matches!(said, Ok(Ok(why)) if why.as_deref().is_some_and(|why| why.contains(HUB_BUSY)))
}

/// When an exchange under way last brought something.
pub type Moving = Arc<Mutex<Instant>>;

fn moves(moving: &Moving) {
    *moving.lock() = Instant::now();
}

/// One exchange asked on a line, and where its answer goes.
pub enum Job {
    Window {
        ask: Ask,
        moving: Moving,
        answer: oneshot::Sender<Result<Box<fastctx_types::asset_peers::Window>, String>>,
    },
    Heads {
        ask: Ask,
        moving: Moving,
        answer: oneshot::Sender<Result<Vec<Head>, String>>,
    },
    Frames {
        ask: Ask,
        moving: Moving,
        answer: oneshot::Sender<Result<Vec<wire::Frame>, String>>,
    },
    Objects {
        ask: Ask,
        wanted: Vec<wire::ObjectRef>,
        moving: Moving,
        answer: oneshot::Sender<Result<Vec<Option<Vec<u8>>>, String>>,
    },
}

/// What a machine said where an answer of another kind was due.
fn refused(told: Told) -> String {
    match told {
        Told::Failed { why } => format!("{REFUSED}{why}"),
        Told::Busy => BUSY.into(),
        _ => "it answered with something else".into(),
    }
}

async fn heads_on(stream: &mut Stream, ask: &Ask, moving: &Moving) -> Result<Vec<Head>, String> {
    stream.tell(ask).await?;
    moves(moving);
    match stream.told::<Told>("where a machine's streams stand").await? {
        Told::Heads { heads } => Ok(heads),
        other => Err(refused(other)),
    }
}

async fn frames_on(stream: &mut Stream, ask: &Ask, moving: &Moving) -> Result<Vec<wire::Frame>, String> {
    stream.tell(ask).await?;
    moves(moving);
    let mut frames = match stream.told::<Told>("a machine's frames").await? {
        Told::Frames { frames } => frames,
        other => return Err(refused(other)),
    };
    moves(moving);
    let bodies = stream.given(FRAME_BYTES as u64 + APART_FRAME_BYTES, "the frames' bodies").await?;
    let mut rest = bodies.as_slice();
    for frame in &mut frames {
        let length = frame.apart as usize;
        if !frame.body.0.is_empty() || length > rest.len() {
            return Err("the frames' bodies are not as long as the frames said".into());
        }
        let (body, after) = rest.split_at(length);
        frame.body = body.to_vec().into();
        frame.apart = 0;
        rest = after;
    }
    if !rest.is_empty() {
        return Err("more bytes of bodies came than the frames said".into());
    }
    Ok(frames)
}

/// Takes the objects `wanted` as they come, each whole into `given`: those
/// that came before the line failed are there all the same.
async fn objects_on(
    stream: &mut Stream,
    ask: &Ask,
    wanted: &[wire::ObjectRef],
    moving: &Moving,
    given: &mut Vec<Option<Vec<u8>>>,
) -> Result<(), String> {
    stream.tell(ask).await?;
    moves(moving);
    for (index, object) in wanted.iter().enumerate() {
        match stream.told::<Told>("a machine's word on an object").await? {
            Told::Object { index: said, given: true, .. } if said as usize == index => {
                let mut bytes = Vec::with_capacity(object.size as usize);
                while (bytes.len() as u64) < object.size {
                    moves(moving);
                    let run =
                        stream.given(RUN_BYTES.min(object.size - bytes.len() as u64), "an object's bytes").await?;
                    if run.is_empty() {
                        return Err("an object's bytes ended before its length".into());
                    }
                    bytes.extend_from_slice(&run);
                }
                given.push(Some(bytes));
            }
            Told::Object { index: said, given: false, .. } if said as usize == index => given.push(None),
            other if index == 0 => return Err(refused(other)),
            _ => return Err("its words on the objects do not come one for each, in order".into()),
        }
        moves(moving);
    }
    Ok(())
}

/// Carries a line: each exchange asked on it in turn, until one fails or
/// nothing is asked for a while. An exchange the one that asked waits for
/// no more is let go where it is. Dropping the connection ends the call.
async fn carry(mut stream: Stream, mut jobs: mpsc::Receiver<Job>) -> Result<(), String> {
    while let Ok(Some(job)) = tokio::time::timeout(KEPT_FOR, jobs.recv()).await {
        let went = match job {
            Job::Window { ask, moving, mut answer } => {
                let done = tokio::select! {
                    done=async {
                        stream.tell(&ask).await?;
                        moves(&moving);
                        match stream.told::<Told>("the latest timeline page").await? {
                            Told::Window {page}=>Ok(page),
                            other=>Err(refused(other)),
                        }
                    }=>done,
                    ()=answer.closed()=>break,
                };
                let went = done.is_ok();
                let _ = answer.send(done);
                went
            }
            Job::Heads { ask, moving, mut answer } => {
                let done = tokio::select! {
                    done = heads_on(&mut stream, &ask, &moving) => done,
                    () = answer.closed() => break,
                };
                let went = done.is_ok();
                let _ = answer.send(done);
                went
            }
            Job::Frames { ask, moving, mut answer } => {
                let done = tokio::select! {
                    done = frames_on(&mut stream, &ask, &moving) => done,
                    () = answer.closed() => break,
                };
                let went = done.is_ok();
                let _ = answer.send(done);
                went
            }
            Job::Objects { ask, wanted, moving, mut answer } => {
                let mut given = Vec::with_capacity(wanted.len());
                let done = tokio::select! {
                    done = objects_on(&mut stream, &ask, &wanted, &moving, &mut given) => done,
                    () = answer.closed() => break,
                };
                let went = done.is_ok();
                let _ = answer.send(match done {
                    Err(why) if given.is_empty() => Err(why),
                    // Those that came whole are kept; the rest are asked
                    // for again.
                    _ => {
                        given.resize_with(wanted.len(), || None);
                        Ok(given)
                    }
                });
                went
            }
        };
        // What was said and sent part way cannot be told from the next
        // exchange: the line ends.
        if !went {
            break;
        }
    }
    Ok(())
}

impl Line {
    pub fn closed(&self) -> bool {
        self.jobs.is_closed()
    }

    pub fn open(link: &Arc<Link>, to: &MachineName) -> Result<Self, String> {
        let account =
            speaker(link, to).ok_or_else(|| format!("no account logged in here may ask {to} of its conversations"))?;
        let (jobs, taken) = mpsc::channel::<Job>(1);
        let feed: Feed = Box::new(move |stream| Box::pin(carry(stream, taken)));
        let (link, to) = (link.clone(), to.clone());
        let (said, ended) = tokio::sync::watch::channel(None);
        fastctx_platform::task::spawn(async move {
            let why = match link.call_with_stream(&to, &account, Purpose::Agents, RemoteCall::Assets, feed).await {
                Ok(Ok(_)) => String::new(),
                Ok(Err(failure)) => failure.message,
                Err(failure) => failure.to_string(),
            };
            let _ = said.send(Some(why));
        });
        Ok(Line { jobs, ended })
    }
}

/// Asks one exchange on `line` and waits for its answer for as long as the
/// exchange brings something every `quiet` at least.
pub async fn asked_on<T>(
    line: &Line,
    to: &MachineName,
    quiet: Duration,
    job: &impl Fn(Moving, oneshot::Sender<Result<T, String>>) -> Job,
) -> Result<T, String> {
    let moving: Moving = Arc::new(Mutex::new(Instant::now()));
    let (answer, answered) = oneshot::channel();
    line.jobs.send(job(moving.clone(), answer)).await.map_err(|_| format!("the line to {to} ended"))?;
    tokio::pin!(answered);
    loop {
        tokio::select! {
            done = &mut answered => return done.unwrap_or_else(|_| Err(format!("{to} did not take the line"))),
            () = tokio::time::sleep(LOOKED_AT_EVERY) => {
                let still = moving.lock().elapsed();
                // Waited for no more, the exchange is let go on the line
                // (`carry`), and the line with it.
                if still > quiet {
                    return Err(format!("{to} brought nothing for {} s", still.as_secs()));
                }
            }
        }
    }
}
