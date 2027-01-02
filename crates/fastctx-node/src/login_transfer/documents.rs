//! The hub retains versioned plans, notes and project memberships. The
//! destination must resolve the same project id, not just a matching name.
//! No account-wide files or unrelated working copies enter the packet.
use super::*;
use crate::ledger::names;
use fastctx_types::{
    TownName,
    access::TownId,
    replicas::{Document, Scope},
};

pub(super) type Projects = BTreeMap<TownName, TownId>;

pub(super) fn projects(world: &WorldDir, ticket: &Ticket, rooms: &[Room]) -> Result<Projects> {
    let mut projects = Projects::new();
    for room in rooms {
        let directory = world.conversation(&room.id);
        let about = crate::residents::read_about(&directory)?;
        let places = crate::residents::read_places(&directory, &about)?;
        let Some(town) = places.now() else { continue };
        if projects.contains_key(town) {
            continue;
        }
        let place = names::place(world, town)?.with_context(|| format!("{} has no registered project", room.id))?;
        ensure!(place.hub == ticket.hub, "{} uses a project on a different network", room.id);
        projects.insert(town.clone(), place.town);
    }
    Ok(projects)
}

pub(super) fn settled(local: &Local, ticket: &Ticket, rooms: &[Room], projects: &Projects) -> Result<()> {
    let world = &local.world;
    let mut scopes = BTreeSet::from([fastctx_types::memories::PERSONAL.to_owned()]);
    for (town, id) in projects {
        scopes.insert(id.to_string());
        let file = world.town(town).path().join("description.md");
        crate::town::description_intake::settled_for_transfer(&file)?;
    }
    crate::memories::files::settled(&local.places.root, &ticket.hub, &ticket.owner, ticket.opened, scopes.into_iter())?;
    let copies = world.path().join("replicas/copies");
    if !files::present(&copies)? {
        return Ok(());
    }
    let selected: BTreeSet<_> = rooms.iter().map(|room| &room.id).collect();
    for item in fs::read_dir(copies)? {
        let item = item?;
        if item.path().extension().is_none_or(|e| e != "json") {
            continue;
        }
        let copy: crate::replicas::state::Copy = files::read(&item.path())?;
        if copy.account.hub != ticket.hub {
            continue;
        }
        let relevant = match &copy.head.document {
            Document::Plan { owner } => selected.contains(&owner.resident),
            Document::History { scope: Scope::Conversation { conversation }, .. } => {
                selected.contains(&conversation.address.resident)
            }
            Document::History { scope: Scope::Project { town, .. }, .. } => projects.values().any(|id| id == town),
        };
        if !relevant {
            continue;
        }
        ensure!(copy.pending.is_empty(), "a plan or note has pending edits: {}", copy.path.display());
        let unsaved = crate::replicas::unsaved::folder(world, &copy.id());
        ensure!(
            !files::present(&unsaved)? || fs::read_dir(&unsaved)?.next().is_none(),
            "recover unpublished edits under {} before transfer",
            unsaved.display()
        );
        if copy.head.retired || !files::present(&copy.path)? {
            continue;
        }
        let path = &copy.path;
        let meta = fs::symlink_metadata(path)?;
        let expected = copy.projected.as_ref().map_or(&copy.body, |p| &p.text);
        ensure!(
            path.starts_with(world.path())
                && fs::canonicalize(path)? == *path
                && meta.is_file()
                && meta.len() <= 64 << 20
                && expected.held_in(&fs::read(path)?),
            "sync the pending plan or note edit in {} before moving this login",
            path.display()
        );
    }
    Ok(())
}

pub(super) fn bind(world: &WorldDir, ticket: &Ticket, projects: &Projects, install: bool) -> Result<()> {
    for (name, id) in projects {
        let place = names::Place { hub: ticket.hub.clone(), town: id.clone() };
        if let Some(other) = names::place(world, name)? {
            ensure!(other == place, "a different project at the destination has the name {name}");
        } else if install {
            // The local coordinate alone grants neither membership nor
            // access to a description, archive or working folder.
            ensure!(names::claim(world, name, &place)? == place, "the project named {name} changed");
        }
    }
    Ok(())
}
