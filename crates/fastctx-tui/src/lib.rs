//! The World in a terminal (`world-gui.md`): projects, the agents in them,
//! the machines, and conversations with any agent on any machine, drawn in
//! the World's design language and read through `fastctx_client`, the one
//! layer every interface reads the World through.

// This crate does not depend on fastctx-platform: its locks are the standard
// library's.
#![allow(clippy::disallowed_types)]

pub mod app;
pub mod asks;
pub mod design;
pub mod editor;
pub mod feed;
pub mod input;
pub mod kit;
pub mod language;
pub mod managed;
pub mod markdown;
pub mod over;
pub mod pages;
pub mod paint;
pub mod places;
#[cfg(feature = "preview")]
pub mod preview;
pub mod reach;
#[cfg(feature = "preview")]
pub mod script;
pub mod sessions;
pub mod terminal;
pub mod text;
pub mod transcript;
pub mod view;
pub mod who;
pub mod words;

use std::time::Duration;

use anyhow::Context as _;
use fastctx_client::World;
use fastctx_types::calls::HostCommand;
use tokio::sync::mpsc;
use tokio::time::MissedTickBehavior;

use crate::app::{App, Work};
use crate::design::Look;
use crate::feed::{Feeds, Subs};
use crate::input::Input;
use crate::terminal::Screen;
use crate::words::{Lang, Words};

/// How often a mark of something happening is redrawn as it breathes: ten
/// frames a second is smooth for a slow fade and quiet for the terminal.
const BREATH: Duration = Duration::from_millis(100);

/// Runs the TUI until the user leaves it.
pub fn run() -> anyhow::Result<()> {
    let world = World::here_keeping().context("finding this user's World")?;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(live(world))
}

async fn live(world: World) -> anyhow::Result<()> {
    // Read before anything changes the console's modes.
    let depth = design::depth().context("reading what the terminal can show")?;
    let look = Look { depth, theme: design::theme() };
    let mut screen = Screen::open().context("taking the terminal")?;
    screen.ground(look.rim()).context("asking the terminal for the interface's ground")?;
    let (input_sender, mut inputs) = mpsc::unbounded_channel();
    input::start(input_sender.clone()).context("reading the terminal's input")?;
    // The language asked for, or the one this computer's interfaces speak;
    // the first time, the user chooses it, and the graphical interface
    // speaks it after.
    let features = world.features().await.ok();
    let lang =
        match words::asked().or_else(|| features.as_ref().and_then(|features| features.spoken()).and_then(Lang::of)) {
            Some(lang) => lang,
            None => {
                let Some(chosen) = language::choose(&mut screen, &mut inputs, look, words::system()).await? else {
                    return Ok(());
                };
                // A node that cannot keep it asks again next time.
                let _ = world.set_language(chosen.tag()).await;
                chosen
            }
        };
    let words = Words::new(lang);
    // A managed machine has its one screen, and the World only once it is
    // one no longer.
    if let Ok(accounts) = world.accounts().await
        && let Some(managed) = managed::Managed::of(&accounts)
        && managed::show(&world, &mut screen, &mut inputs, look, &words, managed).await?
    {
        return Ok(());
    }
    let app = App::new(look, words);
    let failed = attend(world, app, &mut screen, input_sender, inputs).await?;
    drop(screen);
    match failed {
        Some(why) => anyhow::bail!("the terminal's input could not be read: {why}"),
        None => Ok(()),
    }
}

/// What the interface is drawn on and gives over to another program: the
/// terminal, or a screen kept in memory that a script reads
/// (`crate::script`).
pub(crate) trait Surface {
    fn draw(&mut self, app: &mut App) -> std::io::Result<()>;

    /// Gives the terminal to `command` until it exits: its exit code when
    /// it had one, or why it could not be started.
    fn hand_over(
        &mut self,
        input: &mpsc::UnboundedSender<Input>,
        command: &HostCommand,
    ) -> std::io::Result<Result<Option<i32>, String>>;

    /// Tells the user of something that ended while the terminal was not
    /// in front.
    fn notify(&mut self, title: &str, body: &str) -> std::io::Result<()>;
}

impl Surface for Screen {
    fn draw(&mut self, app: &mut App) -> std::io::Result<()> {
        self.terminal.draw(|frame| app.draw(frame)).map(|_| ())
    }

    fn hand_over(
        &mut self,
        input: &mpsc::UnboundedSender<Input>,
        command: &HostCommand,
    ) -> std::io::Result<Result<Option<i32>, String>> {
        let returned = Screen::hand_over(self, input, || fastctx_client::host::run(command))?;
        Ok(returned.map(|status| status.code()).map_err(|error| error.to_string()))
    }

    fn notify(&mut self, title: &str, body: &str) -> std::io::Result<()> {
        Screen::notify(self, title, body).map(|_| ())
    }
}

/// Shows the interface on `surface` and answers what comes in on `inputs`
/// until the user leaves it. Gives why the input could not be read, where
/// that is how it ended.
pub(crate) async fn attend<S: Surface>(
    world: World,
    mut app: App,
    surface: &mut S,
    input_sender: mpsc::UnboundedSender<Input>,
    mut inputs: mpsc::UnboundedReceiver<Input>,
) -> anyhow::Result<Option<String>> {
    let (answer_sender, mut answers) = mpsc::unbounded_channel();
    let mut feeds = Feeds::new(world.clone(), answer_sender.clone());
    let mut subs = Subs::new(world.clone(), answer_sender.clone());
    let (features_sender, mut features) = mpsc::unbounded_channel();
    let following = tokio::spawn(feed::features(world.clone(), features_sender));
    let (world_sender, mut worlds) = mpsc::unbounded_channel();
    let watching = tokio::spawn(feed::world(world.clone(), world_sender));
    let mut breath = tokio::time::interval(BREATH);
    breath.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // Times on the screen are read to the minute and counted in seconds.
    let mut clock = tokio::time::interval(Duration::from_secs(1));
    clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut failed = None;
    // The page the interface opens on asks what it shows, as every page
    // opened after it does.
    for (page, work) in app.begin() {
        match work {
            Work::Job(job) => feed::run(world.clone(), answer_sender.clone(), page, *job),
            Work::Ask(ask) => ask.run(world.clone(), answer_sender.clone(), page),
        }
    }
    loop {
        feeds.follow(app.feed());
        subs.follow(app.subs());
        app.tick();
        surface.draw(&mut app)?;
        let works = tokio::select! {
            input = inputs.recv() => match input {
                Some(Input::Failed(why)) => {
                    failed = Some(why);
                    break;
                }
                Some(input) => {
                    // Whatever else was typed meanwhile is taken with it:
                    // the screen is drawn once for all of it.
                    let mut works = app.input(input);
                    while let Ok(more) = inputs.try_recv() {
                        if let Input::Failed(why) = more {
                            failed = Some(why);
                            break;
                        }
                        works.extend(app.input(more));
                    }
                    if failed.is_some() {
                        break;
                    }
                    works
                }
                None => break,
            },
            Some((page, data)) = answers.recv() => {
                #[cfg(feature = "preview")]
                script::came(page, &data);
                app.data(page, data)
            }
            Some(changed) = features.recv() => {
                app.features(changed);
                Vec::new()
            }
            Some(now) = worlds.recv() => {
                app.world(now);
                Vec::new()
            }
            _ = breath.tick(), if app.animating() => Vec::new(),
            _ = clock.tick() => Vec::new(),
        };
        // What a script tells the page on the screen.
        #[cfg(feature = "preview")]
        let works = {
            let mut works = works;
            for event in script::told() {
                works.extend(app.data_top(app::Data::Event(event)));
            }
            works
        };
        let run = |works: Vec<(u64, Work)>| {
            for (page, work) in works {
                match work {
                    Work::Job(job) => feed::run(world.clone(), answer_sender.clone(), page, *job),
                    Work::Ask(ask) => ask.run(world.clone(), answer_sender.clone(), page),
                }
            }
        };
        run(works);
        // The terminal goes to an agent's own program; the World goes on
        // meanwhile, and what it says waits to be drawn.
        if let Some((page, command)) = app.take_handed() {
            let returned = surface.hand_over(&input_sender, &command)?;
            run(app.data(page, app::Data::Returned(returned)));
        }
        // A turn that ended is told of only when the terminal is not in
        // front; a terminal that cannot be told is told nothing.
        for (title, body) in app.notices() {
            surface.notify(&title, &body)?;
        }
        if app.quit {
            break;
        }
    }
    // What the pages leave to be done as they close, such as words typed
    // written where they are kept: given a moment, not waited on for long.
    let leaving: Vec<_> = app.leaving().into_iter().map(|ask| tokio::spawn(ask.done(world.clone()))).collect();
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        for left in leaving {
            let _ = left.await;
        }
    })
    .await;
    drop(feeds);
    drop(subs);
    following.abort();
    watching.abort();
    Ok(failed)
}
