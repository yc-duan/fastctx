//! The same keys name typed entries on both ends of a directory update.

use crate::directory::{Account, ActsFor, Assist, LoginPlan, Member, Project, Share};
use fastctx_types::accounts::TokenSeen;
use serde::Deserialize as _;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::Arc;

/// An entry of a list sent entry by entry.
pub(super) trait Entry: Sized {
    /// Its name as the hub gives it (`name_of`): the values of its key's
    /// fields (`KEYED`), in order, as a JSON array.
    fn name(&self) -> serde_json::Result<String>;
    fn read(value: &Value) -> serde_json::Result<Self>;
}

/// The fields of an entry type that name an entry, as `KEYED` lists them.
trait Keyed: DeserializeOwned {
    fn name(&self) -> serde_json::Result<String>;
}

impl<T: Keyed> Entry for Arc<T> {
    fn name(&self) -> serde_json::Result<String> {
        T::name(self)
    }

    fn read(value: &Value) -> serde_json::Result<Self> {
        T::deserialize(value).map(Arc::new)
    }
}

impl Entry for TokenSeen {
    fn name(&self) -> serde_json::Result<String> {
        serde_json::to_string(&(&self.key,))
    }

    fn read(value: &Value) -> serde_json::Result<Self> {
        Self::deserialize(value)
    }
}

impl Keyed for Member {
    fn name(&self) -> serde_json::Result<String> {
        serde_json::to_string(&(&self.name,))
    }
}

impl Keyed for Account {
    fn name(&self) -> serde_json::Result<String> {
        serde_json::to_string(&(&self.name,))
    }
}

impl Keyed for Project {
    fn name(&self) -> serde_json::Result<String> {
        serde_json::to_string(&(&self.town,))
    }
}

impl Keyed for Share {
    fn name(&self) -> serde_json::Result<String> {
        serde_json::to_string(&(&self.machine, &self.account))
    }
}

impl Keyed for Assist {
    fn name(&self) -> serde_json::Result<String> {
        serde_json::to_string(&(&self.machine, &self.account, &self.agent, &self.home))
    }
}

impl Keyed for ActsFor {
    fn name(&self) -> serde_json::Result<String> {
        serde_json::to_string(&(&self.machine, &self.account))
    }
}

impl Keyed for LoginPlan {
    fn name(&self) -> serde_json::Result<String> {
        serde_json::to_string(&(&self.machine, &self.agent, &self.home))
    }
}
