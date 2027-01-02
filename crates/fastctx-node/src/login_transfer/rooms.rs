//! A resident is selected by login, never by its title, actor or project.
//! The about file records birth, including the original machine. Only the
//! local execution home and routes between co-moving residents are rebound.
use super::*;
use fastctx_storage::rusqlite::Connection;
use fastctx_types::{
    access::Acting,
    layout::{ConversationDir, Kind},
    residents::{About, Activity, Origin},
};

pub(super) fn select(local: &Local, view: &View, profile: &Profile, ticket: &Ticket) -> Result<Vec<Room>> {
    let signer = local.key()?;
    let mut rooms = Vec::new();
    let mut sessions = BTreeSet::new();
    for kept in local.world.kept()? {
        let Kind::Home(id) = kept.kind else { continue };
        let dir = kept.directory;
        if !files::present(&dir.about())? {
            continue;
        }
        ensure!(
            fs::symlink_metadata(dir.path())?.is_dir() && fs::symlink_metadata(dir.about())?.is_file(),
            "unexpected link at {id}"
        );
        let about = crate::residents::read_about(&dir)?;
        if about.host.agent != profile.agent {
            continue;
        }
        let belongs = about.home.as_ref().map_or(profile.default, |h| crate::homes::same_dir_now(h, &profile.dir));
        if let Some(login) = &about.login {
            let known = login == &profile.id || profile.previous.contains(login);
            ensure!(
                known == belongs,
                "the login id and directory disagree for {id}; resolve this before moving a login"
            );
        }
        if !belongs {
            continue;
        }
        if about.focus.machines.iter().any(|f| view.is_me(&f.machine.name) && !f.folders.is_empty()) {
            bail!("{id} still uses working folders on the source; relocate them and update its focus first");
        }
        ensure!(about.id == id, "conversation directory and id differ for {id}");
        if let Acting::Accounts { accounts } = &about.acting {
            ensure!(accounts.iter().all(|a| a.hub == view.hub), "a conversation belongs to a different network: {id}");
        }
        if let Some(now) = crate::residents::read_now(&dir)? {
            ensure!(
                now.turn.is_none() && now.activity != Activity::Busy && !now.waiting_for_user && now.owed.is_empty(),
                "{id} is still busy; wait for it to settle"
            );
        }
        ensure!(
            crate::residents::read_sealed(&dir)?.is_none() && crate::residents::read_stopped(&dir)?.is_none(),
            "{id} is sealed or stopped for good; it cannot migrate"
        );
        for marker in
            ["host-deleted", "records.sqlite3", "streams-released.json", "streams-adopted.json", "login-incoming"]
        {
            ensure!(!files::present(&dir.path().join(marker))?, "{id} has an incomplete removal or transfer: {marker}");
        }
        if let Some(session) = &about.session {
            ensure!(sessions.insert(session.clone()), "a native session has multiple residents");
        } else {
            ensure!(!about.world_managed(), "{id} has no assigned host session yet");
        }
        let isolation = files::optional::<bool>(&dir.path().join("host-isolation.json"))?.unwrap_or(false);
        ensure!(
            isolation || !about.born_as.iter().flatten().any(|a| a.assisted),
            "{id} has no matching host isolation record"
        );
        let appointment = match &about.acting {
            Acting::Accounts { accounts } => {
                ensure!(accounts.len() == 1, "{id} serves more than one account; split its ownership before transfer");
                let account = &accounts.iter().next().context("missing opener")?.account;
                if account == &ticket.owner {
                    None
                } else {
                    use fastctx_net::login_transfer::Residence;
                    let born = about.born_as.as_ref().and_then(|list| list.iter().find(|a| &a.account == account));
                    let opened = born
                        .map(|a| a.generation)
                        .or_else(|| view.account(account).map(|a| a.opened))
                        .with_context(|| format!("the account generation of {id} is unknown"))?;
                    let room = Residence {
                        operation: ticket.operation.clone(),
                        resident: id.clone(),
                        born_at: about.born_at,
                        account: account.clone(),
                        opened,
                        grant: born.and_then(|b| b.grant.clone()),
                        scope: Residence::key(&ticket.hub, account, &id),
                        inherited: Vec::new(),
                    };
                    Some(Signed::new(&signer, Domain::LoginResidence, &room))
                }
            }
            Acting::Here => None,
        };
        let guest = appointment.is_some();
        let appointment = match appointment {
            Some(proof) => proof,
            None => {
                ensure!(
                    !about
                        .born_as
                        .iter()
                        .flatten()
                        .any(|b| b.account == ticket.owner && b.hub == ticket.hub && b.generation != ticket.opened),
                    "{id} belongs to an earlier account incarnation"
                );
                let personal = fastctx_net::login_transfer::Residence {
                    operation: ticket.operation.clone(),
                    resident: id.clone(),
                    born_at: about.born_at,
                    account: ticket.owner.clone(),
                    opened: ticket.opened,
                    grant: None,
                    scope: String::new(),
                    inherited: Vec::new(),
                };
                Signed::new(&signer, Domain::LoginResidence, &personal)
            }
        };
        rooms.push(Room {
            id,
            session: about.session,
            isolation,
            archived: crate::residents::read_removed(&dir)?.is_some(),
            appointment,
            guest,
            records: String::new(),
            original: None,
            streams: Vec::new(),
            history: None,
            exchanges: BTreeMap::new(),
        });
    }
    Ok(rooms)
}

pub(super) fn settled(world: &WorldDir, db: &Connection, room: &Room) -> Result<()> {
    quiescent::room(world, db, &room.id)
}

pub(super) fn check_target(world: &WorldDir, db: &Connection, room: &Room, source: &Path) -> Result<()> {
    let dir = world.conversation(&room.id);
    ensure!(!files::present(dir.path())?, "the target already has a room named {}", room.id);
    crate::risk::not_moved_sealed(world, room.id.as_str())?;
    records::exporting::check_arrival(db, source, room.id.as_str(), &room.records)?;
    let about: About = files::read(&source.join("about"))?;
    ensure!(about.id == room.id && about.session == room.session, "a conversation identity changed");
    for session in room.exchanges.keys() {
        ensure!(
            !session.is_empty() && session.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
            "invalid exchange name"
        );
        ensure!(
            !files::present(&world.path().join("claude").join(session))?,
            "the destination already knows a Claude exchange"
        );
    }
    Ok(())
}

pub(super) fn prepare(
    root: &Path,
    manifest: &Manifest,
    ticket: &Ticket,
    home: &Path,
    signer: &SecretKey,
) -> Result<()> {
    let ids: BTreeSet<_> = manifest.rooms.iter().map(|r| r.id.clone()).collect();
    for room in &manifest.rooms {
        let dir = ConversationDir::at(&root.join("rooms").join(room.id.as_str()));
        let mut about = crate::residents::read_about(&dir)?;
        ensure!(about.host.agent == ticket.agent && about.id == room.id, "mismatched conversation or host");
        addresses::stage(dir.path(), &about, &manifest.source_root, ticket, signer, &room.appointment)?;
        about.home = Some(home.to_path_buf());
        // A legacy room has no immutable id. Only join it to this login
        // after matching its native session in that exact home.
        if about.world_managed() {
            about.login = Some(manifest.profile.id.clone());
        }
        let rebind = |address: &mut fastctx_types::Address| {
            if address.machine == ticket.source.name && ids.contains(&address.resident) {
                address.machine = ticket.target.name.clone();
            }
        };
        if let Some(origin) = &mut about.forked_from {
            rebind(origin);
        }
        if let Some(mut now) = crate::residents::read_now(&dir)? {
            let prior = now.answering.clone();
            for address in &mut now.answering {
                rebind(address);
            }
            if now.answering != prior {
                files::write(&dir.now(), &now)?;
            }
        }
        if let Origin::Colleague { asked_by, .. } = &mut about.origin {
            rebind(asked_by);
        }
        for selected in &mut about.focus.machines {
            if selected.machine.name == ticket.source.name {
                ensure!(
                    selected.folders.is_empty(),
                    "{} points at files on the retiring machine; relocate those working folders first",
                    room.id
                );
                selected.machine.name = ticket.target.name.clone();
            }
        }
        files::write(&dir.about(), &about)?;
        // Resolve the working copy against the authoritative record at the
        // new address, not an earlier turn's cached machine.
        files::discard(&dir.path().join("working-from.json"))?;
    }
    Ok(())
}

pub(super) fn link_exchanges(world: &WorldDir, room: &Room) -> Result<()> {
    if !room.isolation && !room.exchanges.is_empty() {
        let directory = world.conversation(&room.id);
        let about = crate::residents::read_about(&directory)?;
        let places = crate::residents::read_places(&directory, &about)?;
        fastctx_platform::ensure_private_dir(&world.standing(places.now()))?;
    }
    for session in room.exchanges.keys() {
        let source = world.conversation(&room.id).claude_exchange(session);
        let dir = fastctx_hosts::claude::exchange::sessions(world.path());
        files::ensure_parent(&dir)?;
        let path = dir.join(session);
        if !files::present(&path)? {
            std::os::unix::fs::symlink(&source, &path)?;
        }
        ensure!(fs::read_link(&path)? == source, "a conflicting Claude session appeared");
        fastctx_platform::durable_file::sync_directory(&dir)?;
    }
    Ok(())
}
