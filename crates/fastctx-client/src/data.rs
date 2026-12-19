//! Device inventory, account storage and explicit cleanup operations.

use fastctx_types::data::{DataCall, DataReply};
use fastctx_types::{Call, Reply};

use crate::world::{Error, World};

impl World {
    pub(crate) async fn file_holder(
        &self,
        source: &mut fastctx_types::attachments::AttachmentSource,
    ) -> Result<(), Error> {
        let fastctx_types::attachments::AttachmentSource::Upload(receipt) = source else { return Ok(()) };
        let Some(original) = receipt.original.clone() else { return Ok(()) };
        match self.data(DataCall::LocateFile { original, file: receipt.file.clone() }).await? {
            DataReply::Located { machine } => {
                receipt.owner.machine = machine;
                Ok(())
            }
            other => Err(Error::Unexpected(format!("looking up a file: {other:?}"))),
        }
    }

    /// Storage preferences belong to the account. Cache and disk
    /// management apply to this device alone.
    pub async fn data(&self, call: DataCall) -> Result<DataReply, Error> {
        if self.device().is_some()
            && !matches!(
                call,
                DataCall::List { .. }
                    | DataCall::LocateFile { .. }
                    | DataCall::Histories { .. }
                    | DataCall::Storage { .. }
                    | DataCall::ClearCopies { .. }
            )
        {
            return Err(Error::Other("this device has no local conversation data".into()));
        }
        match self.call(Call::Data(call)).await?.0 {
            Reply::Data(reply) => Ok(reply),
            other => Err(Error::Unexpected(format!("{other:?}"))),
        }
    }
}
