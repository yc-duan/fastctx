//! An unchanged tool answer needs a single snapshot of the context.
//! Recreate the visible sources with live permissions and compare them
//! with the exact rows being delivered. Dirty flags alone cannot prove
//! this after a late SQL commit or a revoke followed by a regrant.

use super::super::{Receipt, parts::Part, records, storage};
use crate::{Node, profile::session::hash};
use fastctx_types::{Address, TownName, residents::About};
use std::io;

struct Expected {
    name: &'static str,
    source: String,
    version: String,
    empty: bool,
}

impl Expected {
    fn matches(&self, block: Option<&storage::Block>) -> bool {
        match block {
            Some(block) => {
                block.source == self.source
                    && block.version == self.version
                    && block.transient == (self.name == "memory")
            }
            None => self.empty,
        }
    }
}

pub(super) fn unchanged(
    node: &Node,
    about: &About,
    town: Option<&TownName>,
) -> io::Result<Option<(Vec<String>, Receipt)>> {
    let id = &about.id;
    let mut expected = Vec::with_capacity(4);
    for part in [Part::User, Part::Project, Part::Focus] {
        let Some(local) = super::read_local(node, id, town, &about.acting, part)? else { return Ok(None) };
        let empty = local.text.is_empty() && local.version.is_empty();
        if local.moved || (empty && local.name == "project" && !storage::withdrawn(&node.world, id, "project")) {
            return Ok(None);
        }
        expected.push(Expected { name: local.name, source: hash(&local.text), version: local.version, empty });
    }
    let directory = crate::memories::directory_text(node, id, town, &about.acting);
    if directory.is_empty() {
        if node.context_bodies.has_text(id, "memory") {
            return Ok(None);
        }
        expected.push(Expected { name: "memory", source: hash(""), version: String::new(), empty: true });
    } else {
        let version = hash(&directory);
        if !node.context_bodies.has_source(id, "memory", &version) || !storage::withdrawn(&node.world, id, "memory") {
            return Ok(None);
        }
        expected.push(Expected { name: "memory", source: version.clone(), version, empty: false });
    }
    let me = Address { machine: node.machine(), resident: id.clone() };
    storage::exists(&node.world, id)?;
    records::read(&node.world, id, |state, blocks| {
        if !expected.iter().all(|candidate| candidate.matches(blocks.get(candidate.name))) {
            return Ok(None);
        }
        Ok(Some(storage::render(&me, &node.context_bodies, &[], state, blocks)))
    })
}
