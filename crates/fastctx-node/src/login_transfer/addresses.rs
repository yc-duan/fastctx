//! The destination signs the old locations it verified while staging a
//! room. A later hop may carry that evidence, not arbitrary former paths
//! from an attachment. No permission is encoded in this routing hint.
use super::*;
use fastctx_types::{Address, HubName, residents::About};

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Arrival {
    pub(super) operation: String,
    pub(super) id: ResidentId,
    pub(super) born_at: jiff::Timestamp,
    pub(super) hub: fastctx_types::access::HubId,
    pub(super) prior: BTreeMap<MachineName, PathBuf>,
    #[serde(default)]
    pub(super) inherited: Vec<Address>,
    #[serde(default)]
    pub(super) file_parent: Option<ResidentId>,
}

pub(super) fn stage(
    dir: &Path,
    about: &About,
    source: &Path,
    ticket: &Ticket,
    key: &SecretKey,
    appointment: &Signed,
) -> Result<()> {
    let seat = ticket.residence(appointment).map_err(anyhow::Error::msg)?;
    ensure!(
        seat.resident == about.id && seat.born_at == about.born_at,
        "the location proof does not belong to this room"
    );
    let mark = dir.join("login-arrival.json");
    let mut prior = BTreeMap::new();
    if let Some(signed) = files::optional::<Signed>(&mark)? {
        let past: Arrival = signed.open(&ticket.source.key, Domain::LoginArrival)?;
        ensure!(
            past.hub == ticket.hub && past.id == about.id && past.born_at == about.born_at,
            "the former address of {} does not match this resident",
            about.id
        );
        prior = past.prior;
    }
    ensure!(source.is_absolute() && prior.len() < 128, "invalid or excessive handoff history");
    prior.insert(ticket.source.name.clone(), source.to_owned());
    let arrival = Arrival {
        operation: ticket.operation.clone(),
        id: about.id.clone(),
        born_at: about.born_at,
        hub: ticket.hub.clone(),
        inherited: seat.inherited,
        file_parent: None,
        prior,
    };
    files::write(&mark, &Signed::new(key, Domain::LoginArrival, &arrival))
}

pub(super) fn load(node: &crate::Node) -> Result<()> {
    let key = SecretKey::load(&node.world.device_key())?.public();
    let mut all = BTreeMap::new();
    let mut known = BTreeMap::new();
    let mut inherited = BTreeSet::new();
    for kept in node.world.kept()? {
        let fastctx_types::layout::Kind::Home(id) = kept.kind else { continue };
        let marker = kept.directory.path().join("login-arrival.json");
        let Some(signed) = files::optional::<Signed>(&marker)? else { continue };
        let arrival: Arrival = signed.open(&key, Domain::LoginArrival)?;
        ensure!(id == arrival.id && valid_operation(&arrival.operation), "misplaced handoff record");
        if let Some(parent) = &arrival.file_parent {
            ensure!(
                arrival.prior.is_empty() && !arrival.inherited.is_empty() && parent != &id,
                "invalid inherited file marker"
            );
        }
        if files::present(&kept.directory.about())? {
            let owner = crate::residents::read_about(&kept.directory)?;
            ensure!(owner.id == id && owner.born_at == arrival.born_at, "the arrival names a different conversation");
            if let Some(parent) = &arrival.file_parent {
                ensure!(
                    owner.forked_from.as_ref().is_some_and(|address| &address.resident == parent),
                    "the inherited files name a different fork"
                );
            }
        }
        if !known.contains_key(&arrival.operation) {
            let dir = node.world.path().join(TRANSFERS).join(&arrival.operation);
            let job: state::Job = files::read(&dir.join("job.json"))?;
            let ticket = job.ticket()?;
            ensure!(
                ticket.operation == arrival.operation
                    && ticket.target.key == key
                    && matches!(job.phase, state::Phase::Installed | state::Phase::Accepted),
                "unexpected arrival"
            );
            known.insert(arrival.operation.clone(), ticket);
        }
        let ticket = &known[&arrival.operation];
        ensure!(
            ticket.hub == arrival.hub
                && (arrival.file_parent.is_some() || arrival.prior.contains_key(&ticket.source.name))
                && id.agent() == ticket.agent,
            "the arrival does not match its handoff"
        );
        inherited.extend(arrival.inherited.iter().cloned());
        all.insert(id, arrival);
    }
    *node.logins.inherited.lock() = inherited;
    *node.logins.moved.lock() = all;
    Ok(())
}

pub(super) fn former(local: &Local, id: &ResidentId, ticket: &Ticket) -> Result<BTreeSet<MachineName>> {
    let path = local.world.conversation(id).path().join("login-arrival.json");
    let Some(record) = files::optional::<Signed>(&path)? else { return Ok(BTreeSet::new()) };
    let arrived: Arrival = record.open(&ticket.source.key, Domain::LoginArrival)?;
    ensure!(arrived.hub == ticket.hub && arrived.id == *id, "unexpected former host in {id}");
    Ok(arrived.prior.into_keys().chain(arrived.inherited.into_iter().map(|a| a.machine)).collect())
}

pub(crate) fn mark_hosts(node: &crate::Node, rows: &mut [fastctx_types::town::ResidentNow]) {
    let arrivals = node.logins.moved.lock();
    if arrivals.is_empty() {
        return;
    }
    for row in rows {
        let Some(arrival) = arrivals.get(&row.about.id) else { continue };
        if arrival.born_at != row.about.born_at || arrival.prior.is_empty() {
            continue;
        }
        row.former_hosts = Some(Box::new(fastctx_types::town::FormerHosts {
            hub: arrival.hub.clone(),
            names: arrival.prior.keys().cloned().collect(),
        }));
    }
}

pub(crate) fn previous(node: &crate::Node, address: &Address, hub: Option<&HubName>) -> Option<PathBuf> {
    let (path, network) = {
        let map = node.logins.moved.lock();
        let arrival = map.get(&address.resident)?;
        (arrival.prior.get(&address.machine)?.clone(), arrival.hub.clone())
    };
    if hub.is_some_and(|name| node.link_of(&network).is_none_or(|link| link.hub_name() != *name)) {
        return None;
    }
    Some(path)
}
