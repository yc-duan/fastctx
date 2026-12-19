//! Snapshot the body rows needed by a bounded scope page. Membership
//! is still evaluated against the requested directory, including pending
//! shares and the account incarnation of every frozen member.

use super::{Bodies, members_now};
use fastctx_net::directory_index::Indexed;
use fastctx_types::MachineName;
use std::{
    collections::{BTreeSet, HashMap},
    io,
};

pub(crate) trait Membership {
    fn members(&self, directory: &Indexed<'_>, body: &str) -> io::Result<BTreeSet<String>>;
}

impl Membership for Bodies {
    fn members(&self, directory: &Indexed<'_>, body: &str) -> io::Result<BTreeSet<String>> {
        Bodies::members(self, directory, body)
    }
}

#[derive(Default)]
pub(crate) struct Snapshot {
    rows: HashMap<String, (String, String)>,
}

impl Snapshot {
    pub(crate) fn read(bodies: &Bodies, ids: BTreeSet<&str>) -> io::Result<Self> {
        if ids.is_empty() {
            return Ok(Self::default());
        }
        let ids = serde_json::to_string(&ids).map_err(io::Error::other)?;
        let rows = bodies
            .control
            .read_now(move |db| {
                let mut statement = db.prepare_cached(
                    "SELECT id, machine, members FROM asset_bodies WHERE id IN (SELECT value FROM json_each(?1))",
                )?;
                let rows = statement.query_map([ids], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
                Ok(rows.collect::<Result<HashMap<_, _>, _>>()?)
            })
            .map_err(io::Error::other)?;
        Ok(Self { rows })
    }

    pub(crate) fn machine(&self, body: &str) -> Option<MachineName> {
        self.rows.get(body)?.0.parse().ok()
    }
}

impl Membership for Snapshot {
    fn members(&self, directory: &Indexed<'_>, body: &str) -> io::Result<BTreeSet<String>> {
        let Some((machine, members)) = self.rows.get(body) else { return Ok(BTreeSet::new()) };
        members_now(directory, body, machine.clone(), members)
    }
}
