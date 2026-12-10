//! A page as the newer ones are written: it asks the World for what it
//! needs itself, as a piece of work that gives back whatever the page will
//! know to read, and names what it follows while it is on the screen. What
//! the earlier pages ask goes through the kinds listed in `crate::app`
//! (`Job`, `Feed`); a page written here adds nothing there.

use std::any::Any;
use std::future::Future;
use std::pin::Pin;

use crossterm::event::KeyEvent;
use fastctx_client::World;
use ratatui::Frame;
use ratatui::layout::Rect;

use crate::app::{Act, Ctx, Data};
use crate::feed::Sender;

/// What came back for a page: the page that asked knows what it is.
pub type Got = Box<dyn Any + Send>;

/// A program the page gave the terminal to exited, with its exit code when
/// it had one, or could not be started: what a page of the newer kind gets
/// in answer to `Act::HandOver`.
pub struct Returned(pub Result<Option<i32>, String>);

type Working = Pin<Box<dyn Future<Output = Got> + Send>>;

/// Work for the World, done beside the screen; what it gives comes back to
/// the page that asked (`View::got`).
pub struct Ask(Box<dyn FnOnce(World) -> Working + Send>);

impl Ask {
    pub fn new<T, F, Fut>(work: F) -> Self
    where
        T: Any + Send,
        F: FnOnce(World) -> Fut + Send + 'static,
        Fut: Future<Output = T> + Send + 'static,
    {
        Self(Box::new(move |world| Box::pin(async move { Box::new(work(world).await) as Got })))
    }

    /// Does the work, and tells no one what it gave: for what a page
    /// leaves to be done as it closes.
    pub async fn done(self, world: World) {
        let _ = (self.0)(world).await;
    }

    /// Does the work and sends what it gave to the page `page`.
    pub fn run(self, world: World, sender: Sender, page: u64) {
        tokio::spawn(async move {
            let got = (self.0)(world).await;
            let _ = sender.send((page, Data::Got(got)));
        });
    }
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ask")
    }
}

type Following = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Something a page follows while it is in the stack: a task by a name,
/// begun when the page first names it and ended when it no longer does.
pub struct Sub {
    pub name: String,
    run: Box<dyn FnOnce(World, Tell) -> Following + Send>,
}

impl Sub {
    pub fn new<F, Fut>(name: impl Into<String>, follow: F) -> Self
    where
        F: FnOnce(World, Tell) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        Self { name: name.into(), run: Box::new(move |world, tell| Box::pin(follow(world, tell))) }
    }

    pub fn start(self, world: World, sender: Sender, page: u64) -> tokio::task::JoinHandle<()> {
        tokio::spawn((self.run)(world, Tell { page, sender }))
    }
}

/// How what a page follows tells the page.
#[derive(Clone)]
pub struct Tell {
    page: u64,
    sender: Sender,
}

impl Tell {
    /// Tells the page; false once the screen is gone, and nothing more is
    /// worth following.
    pub fn tell<T: Any + Send>(&self, value: T) -> bool {
        self.sender.send((self.page, Data::Got(Box::new(value)))).is_ok()
    }
}

/// Something that can be done on a page, as the palette lists it: the
/// page is asked to do it by its id (`View::chosen`).
pub struct Offer {
    pub id: String,
    pub name: String,
    /// Said beside it, quieter.
    pub about: String,
}

impl Offer {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self { id: id.into(), name: name.into(), about: String::new() }
    }

    pub fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }
}

/// A page of the newer kind.
pub trait View {
    /// What it asks of the World as it opens.
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        Vec::new()
    }

    /// What it follows: `top`, whether it is the page on the screen. A page
    /// under another keeps only what must not be missed meanwhile.
    fn subs(&self, _ctx: &Ctx, _top: bool) -> Vec<Sub> {
        Vec::new()
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act;

    fn paste(&mut self, _ctx: &Ctx, _text: String) -> Act {
        Act::Stay
    }

    /// What it asked for, or follows, came.
    fn got(&mut self, _ctx: &Ctx, _got: Got) -> Act {
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect);

    /// Whether anything on it is happening now, so the screen breathes.
    fn animating(&self) -> bool {
        false
    }

    /// Whether it belongs to talking with agents, which shows only while
    /// conversations are on.
    fn of_conversations(&self) -> bool {
        false
    }

    /// A turn's end to tell the user of.
    fn take_notice(&mut self) -> Option<(String, String)> {
        None
    }

    /// Whether something written on it is not saved: leaving the screen
    /// asks first.
    fn unsaved(&self) -> bool {
        false
    }

    /// Whether the keys go to words being typed, so none of them is taken
    /// for a way to another place.
    fn typing(&self) -> bool {
        false
    }

    /// Whether this is the help, which F1 closes rather than opens again.
    fn is_help(&self) -> bool {
        false
    }

    /// What can be done here, for the palette.
    fn menu(&self, _ctx: &Ctx) -> Vec<Offer> {
        Vec::new()
    }

    /// One of the things it offered was chosen.
    fn chosen(&mut self, _ctx: &Ctx, _id: &str) -> Act {
        Act::Stay
    }

    /// The page opened over it closed, and it is on the screen again: what
    /// it reads anew.
    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        Vec::new()
    }

    /// The page closes: what it leaves to be done, its outcome told to no
    /// one.
    fn left(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        Vec::new()
    }
}
