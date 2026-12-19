//! Evaluate the device's holding once per scope and directory snapshot.
//! Rechecking a response builds a new evaluation from the latest snapshot.

use super::{Hold, Scope, hold_known, named_for};
use crate::assets::{ledger_views, retired};
use fastctx_net::directory_index::Indexed;
use fastctx_types::{
    MachineName,
    assets::{Holders, Readers, StreamClass},
};

pub(crate) struct Streams<'a> {
    directory: Indexed<'a>,
    machine: &'a MachineName,
    scope: &'a Scope,
    holding: Hold,
}

impl<'a> Streams<'a> {
    pub(crate) fn known(directory: &Indexed<'a>, machine: &'a MachineName, scope: &'a Scope) -> std::io::Result<Self> {
        let holding = hold_known(directory, machine, scope)?;
        Ok(Self { directory: *directory, machine, scope, holding })
    }

    pub(super) fn in_page(
        directory: &Indexed<'a>,
        machine: &'a MachineName,
        scope: &'a Scope,
        bodies: &dyn super::super::bodies::Membership,
    ) -> std::io::Result<Self> {
        let holding = super::hold_from(directory, machine, scope, Some(bodies))?;
        Ok(Self { directory: *directory, machine, scope, holding })
    }

    pub(crate) fn new(directory: &Indexed<'a>, machine: &'a MachineName, scope: &'a Scope) -> Self {
        Self { directory: *directory, machine, scope, holding: super::hold(directory, machine, scope) }
    }

    pub(crate) fn readable(&self) -> bool {
        self.holding != Hold::No
    }

    fn allows(&self, class: &StreamClass, stream: Option<&str>) -> bool {
        if matches!(self.scope.descriptor.readers, Readers::Project { .. }) {
            return false;
        }
        match (self.holding, class.holders) {
            (Hold::Own | Hold::Copy, _) | (Hold::Made, Holders::Readers) => true,
            (Hold::Named, Holders::Readers) => stream.is_none_or(|name| named_for(&self.directory, self.machine, name)),
            _ => false,
        }
    }

    pub(crate) fn class(&self, class: &StreamClass) -> bool {
        !retired::class(self.scope, class) && self.allows(class, None)
    }

    pub(crate) fn holds(&self, stream: &str) -> bool {
        let descriptor = &self.scope.descriptor;
        let Some(class) = descriptor.class(stream) else { return false };
        if !self.allows(class, Some(stream)) {
            return false;
        }
        if let Readers::Account { account } = &descriptor.readers
            && let Some(name) = stream.strip_prefix("ledger/")
        {
            return ledger_views::holds(&self.directory, account, name);
        }
        true
    }

    pub(crate) fn serves(&self, stream: &str) -> bool {
        !retired::stream(self.scope, stream) && self.holds(stream)
    }
}
