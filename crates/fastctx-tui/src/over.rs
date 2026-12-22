//! What the whole interface lays over the page shown: the palette, which
//! finds the places, the conversations, the projects and what can be done
//! on this page by their names; and the question asked before the screen
//! is left with words written and not saved.

use crossterm::event::KeyEvent;
use fastctx_types::TownName;
use fastctx_types::town::{MachineWho, ResidentNow};
use ratatui::Frame;
use ratatui::layout::Rect;

use crate::app::Ctx;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{Page, project, talk};
use crate::places::Place;
use crate::view::Offer;

pub enum Over {
    Palette(Menu<Go>),
    Leaving(Confirm),
    WhatsNew(crate::whats_new::Highlights),
}

/// Where a line of the palette leads.
#[derive(Clone)]
pub enum Go {
    Place(Place),
    Talk(Box<ResidentNow>, Option<String>),
    Project(TownName),
    /// Something the page shown offered, by its id.
    Here(String),
}

/// What came of a key given to it.
pub enum Went {
    Stay,
    Close,
    Quit,
    Place(Place),
    Open(Box<Page>),
    Here(String),
}

impl Over {
    /// The palette as the World stands: what this page offers first, then
    /// the places, the conversations and the projects.
    pub fn palette(ctx: &Ctx, here: Place, offers: Vec<Offer>) -> Self {
        let words = &ctx.words;
        let mut items = Vec::new();
        for offer in offers {
            items.push(Item::new(offer.name, Go::Here(offer.id)).about(offer.about).group(words.palette_here()));
        }
        for place in Place::all(ctx) {
            if place != here {
                items.push(Item::new(place.name(words), Go::Place(place)).group(words.palette_places()));
            }
        }
        if let Some(world) = ctx.world.as_ref().filter(|_| ctx.conversations) {
            let name_of =
                |town: &TownName| world.towns.iter().find(|one| one.town == *town).map(|one| one.record.name.clone());
            let mut archived = Vec::new();
            for machine in &world.who.machines {
                let MachineWho::Answered { reply, .. } = machine else { continue };
                for resident in &reply.residents {
                    if resident.benched {
                        continue;
                    }
                    let project = resident.town.as_ref().and_then(name_of);
                    let title = crate::who::talk_name(resident);
                    let mut about =
                        format!("{} · {}", words.agent(resident.about.host.agent.as_str()), resident.about.machine);
                    if let Some(project) = &project {
                        about = format!("{about} · {project}");
                    }
                    let item = Item::new(title, Go::Talk(Box::new(resident.clone()), project))
                        .about(about)
                        .also(resident.about.id.as_str());
                    // The archived ones come after everything else.
                    if resident.removed.is_some() {
                        archived.push(item.group(words.palette_archived()));
                    } else {
                        items.push(item.group(words.palette_talks()));
                    }
                }
            }
            for town in &world.towns {
                items.push(
                    Item::new(town.record.name.clone(), Go::Project(town.town.clone()))
                        .about(town.town.to_string())
                        .group(words.projects()),
                );
            }
            items.append(&mut archived);
        }
        Over::Palette(Menu::new("", items).finding())
    }

    /// The question asked before leaving with words unsaved.
    pub fn leaving(ctx: &Ctx) -> Self {
        let words = &ctx.words;
        Over::Leaving(Confirm::new(words.kit_discard_title(), words.leaving_what(), words.kit_discard()).grave())
    }

    pub fn paste(&mut self, text: &str) {
        match self {
            Over::Palette(menu) => menu.paste(text),
            Over::Leaving(confirm) => confirm.paste(text),
            Over::WhatsNew(_) => {}
        }
    }

    pub fn key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Went {
        match self {
            Over::Palette(menu) => match menu.key(key) {
                Chose::Nothing => Went::Stay,
                Chose::Left => Went::Close,
                Chose::Took(Go::Place(place)) => Went::Place(place),
                Chose::Took(Go::Here(id)) => Went::Here(id),
                Chose::Took(Go::Talk(resident, project)) => {
                    let here = ctx.world.as_ref().map(|world| world.here.clone());
                    Went::Open(Box::new(Page::Talk(Box::new(talk::TalkPage::new(*resident, project, here)))))
                }
                Chose::Took(Go::Project(town)) => {
                    Went::Open(Box::new(Page::Project(Box::new(project::ProjectPage::new(town)))))
                }
            },
            Over::WhatsNew(panel) => {
                if panel.key(key) {
                    Went::Close
                } else {
                    Went::Stay
                }
            }
            Over::Leaving(confirm) => match confirm.key(key) {
                Answer::Nothing => Went::Stay,
                Answer::Left => Went::Close,
                Answer::Go => Went::Quit,
            },
        }
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        match self {
            Over::Palette(menu) => menu.draw(ctx, frame, area),
            Over::Leaving(confirm) => confirm.draw(ctx, frame, area),
            Over::WhatsNew(panel) => panel.draw(ctx, frame, area),
        }
    }
}
