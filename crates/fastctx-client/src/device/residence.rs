//! Only conversations and their receipts can move with a login. A machine
//! named as a storage preference or as the host of a new chat cannot.

use super::Device;
use crate::{CallError, Error};
use fastctx_net::link::{Link, residence};
use fastctx_types::{
    Address, ResidentId,
    access::{Acting, Written},
    attachments::UploadTarget,
};
use std::sync::Arc;

impl Device {
    fn links(&self) -> Vec<Arc<Link>> {
        self.sessions().into_iter().map(|session| session.link.clone()).collect()
    }

    pub(crate) async fn destination(&self, id: &ResidentId, at: &Written) -> Result<Written, Error> {
        Ok(residence::conversation(&self.links(), &Acting::Here, id, at).await.map_err(CallError::Failed)?)
    }

    pub(super) async fn receipt_holder(&self, owner: &Address) -> Result<Written, Error> {
        Ok(residence::receipt(&self.links(), &Acting::Here, owner).await.map_err(CallError::Failed)?)
    }

    pub(super) async fn upload_destination(
        &self,
        target: &mut UploadTarget,
        machine: Option<Written>,
    ) -> Result<Written, Error> {
        match target {
            UploadTarget::Sent { machine, target, .. } => {
                if let UploadTarget::Resident { resident } = target.as_ref() {
                    *machine = self.destination(resident, machine).await?;
                }
                Ok(machine.clone())
            }
            UploadTarget::Resident { resident } => self.find(resident, machine).await,
            _ => {
                machine.ok_or_else(|| super::failed("choose a machine for the attachment; a device has no local node"))
            }
        }
    }
}
