//! A member's view sent as what changed since the one it holds
//! (`world-concurrency.md`, 只给有关的，给变化的部分). The hub numbers the
//! views it gives a session (`View::revision`); a change goes as the fields
//! that differ and, of the long lists, the entries that came, changed or
//! went, in the order the whole view has them. A member holding another
//! number than the one a change starts from asks for the whole view.

mod apply;
mod entry;
pub use apply::apply;
use entry::Entry;

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::directory::{Member, View};

/// The lists sent entry by entry, each with the fields that name an entry.
const KEYED: &[(&str, &[&str])] = &[
    ("members", &["name"]),
    ("accounts", &["name"]),
    ("projects", &["town"]),
    ("shares", &["machine", "account"]),
    ("lends", &["machine", "account", "agent", "home"]),
    ("acting", &["machine", "account"]),
    ("plans", &["machine", "agent", "home"]),
    ("tokens", &["key"]),
];

/// The name of `entry` by `key`'s fields; none where it has none of them.
fn name_of(entry: &Value, key: &[&str]) -> Option<String> {
    let fields: Vec<&Value> = key.iter().map(|field| entry.get(*field).unwrap_or(&Value::Null)).collect();
    fields
        .iter()
        .any(|value| !value.is_null())
        .then(|| Value::from(fields.into_iter().cloned().collect::<Vec<_>>()).to_string())
}

/// What changed from the view numbered `base` to the one numbered `revision`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewDelta {
    pub base: u64,
    pub revision: u64,
    /// Fields given anew, whole.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub set: Map<String, Value>,
    /// Fields the view no longer has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unset: Vec<String>,
    /// The long lists, entry by entry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lists: BTreeMap<String, ListDelta>,
}

/// How one long list changed: the entries gone, by name, and those that
/// came or changed, whole. An entry new to the list goes at its end, unless
/// `order` gives the order of every entry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListDelta {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub put: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

/// What changed from `old`, numbered `base`, to `new`, numbered `revision`;
/// none when nothing did.
pub fn between(old: &View, new: &View, base: u64, revision: u64) -> Result<Option<ViewDelta>, serde_json::Error> {
    let mut delta = ViewDelta { base, revision, set: Map::new(), unset: Vec::new(), lists: BTreeMap::new() };
    let a = &old.directory;
    let b = &new.directory;
    delta.list("accounts", &a.accounts, &b.accounts, PartialEq::eq)?;
    delta.list("members", &a.members, &b.members, |a, b| same_member(a, b))?;
    delta.list("shares", &a.shares, &b.shares, PartialEq::eq)?;
    delta.list("lends", &a.assists, &b.assists, PartialEq::eq)?;
    delta.list("acting", &a.acting, &b.acting, PartialEq::eq)?;
    delta.list("plans", &a.plans, &b.plans, PartialEq::eq)?;
    delta.list("projects", &a.projects, &b.projects, PartialEq::eq)?;
    // Empty token lists are absent on the wire, unlike directory lists.
    match (old.tokens.is_empty(), new.tokens.is_empty()) {
        (false, true) => delta.unset.push("tokens".into()),
        (true, false) => {
            delta.set.insert("tokens".into(), serde_json::to_value(&new.tokens)?);
        }
        _ => delta.list("tokens", &old.tokens, &new.tokens, PartialEq::eq)?,
    }
    let rest = |view: &View| {
        let mut rest = view.clone();
        rest.directory = Default::default();
        rest.tokens.clear();
        rest.revision = 0;
        rest
    };
    let (before, after) = (rest(old), rest(new));
    if before != after {
        let (Value::Object(before), Value::Object(after)) =
            (serde_json::to_value(&before)?, serde_json::to_value(&after)?)
        else {
            return Err(serde::ser::Error::custom("a view is not an object"));
        };
        delta.unset.extend(before.keys().filter(|field| !after.contains_key(*field)).cloned());
        delta.set.extend(after.into_iter().filter(|(field, value)| before.get(field) != Some(value)));
    }
    let empty = delta.set.is_empty() && delta.unset.is_empty() && delta.lists.is_empty();
    Ok((!empty).then_some(delta))
}

/// Presence travels on its own clock. Keep this match exhaustive so new
/// member fields cannot silently disappear from the directory.
fn same_member(a: &Member, b: &Member) -> bool {
    let Member {
        name,
        was,
        key,
        kind,
        logins,
        home,
        managed,
        code,
        group,
        direct,
        relay,
        added,
        settled,
        online: _,
        since: _,
        through: _,
        reach: _,
        paths: _,
        strain: _,
        workbench: _,
        desktop_target: _,
        numbers: _,
    } = a;
    *name == b.name
        && *was == b.was
        && *key == b.key
        && *kind == b.kind
        && *logins == b.logins
        && *home == b.home
        && *managed == b.managed
        && *code == b.code
        && *group == b.group
        && *direct == b.direct
        && *relay == b.relay
        && *added == b.added
        && *settled == b.settled
}

impl ViewDelta {
    /// Compare typed entries before producing any JSON. Most views only
    /// update a small scalar or one row in one list.
    fn list<E: Entry + Serialize>(
        &mut self,
        field: &str,
        before: &[E],
        after: &[E],
        same: impl Fn(&E, &E) -> bool,
    ) -> serde_json::Result<()> {
        if before.len() == after.len() && before.iter().zip(after).all(|(a, b)| same(a, b)) {
            return Ok(());
        }
        let names = |entries: &[E]| entries.iter().map(Entry::name).collect::<serde_json::Result<Vec<_>>>();
        let (old_names, new_names) = (names(before)?, names(after)?);
        let old: HashMap<_, _> = old_names.iter().zip(before).collect();
        let new: HashSet<_> = new_names.iter().collect();
        if old.len() != before.len() || new.len() != after.len() {
            self.set.insert(field.to_owned(), serde_json::to_value(after)?);
            return Ok(());
        }
        let removed = old_names.iter().filter(|name| !new.contains(name)).cloned().collect();
        let put = new_names
            .iter()
            .zip(after)
            .filter(|(name, entry)| old.get(name).is_none_or(|before| !same(before, entry)))
            .map(|(_, entry)| serde_json::to_value(entry))
            .collect::<serde_json::Result<_>>()?;
        let default_order = old_names
            .iter()
            .filter(|name| new.contains(name))
            .chain(new_names.iter().filter(|name| !old.contains_key(name)));
        let order = (!default_order.eq(&new_names)).then_some(new_names);
        self.lists.insert(field.to_owned(), ListDelta { removed, put, order });
        Ok(())
    }
}
