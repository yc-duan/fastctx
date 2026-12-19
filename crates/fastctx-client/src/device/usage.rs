//! Usage on a device without a node. Account data and the separate
//! viewer cache can live under different application directories.
use super::{Device, failed};
use crate::Error;
use fastctx_types::{
    MachineName,
    data::{DataReply, Kinds, LocalSpace, Space, Unread},
};

impl Device {
    pub(super) async fn usage(&self, machine: MachineName) -> Result<DataReply, Error> {
        let root = self.directory().to_owned();
        let cache = self.cache.root().to_owned();
        fastctx_platform::task::blocking(move || {
            let mut kinds = Kinds::default();
            let library = root.join("replica");
            let mut total = 0;
            let mut roots = vec![root.as_path()];
            if !cache.starts_with(&root) {
                roots.push(&cache)
            }
            let unread = fastctx_platform::disk_usage::visit_many(roots, |path, _, bytes| {
                total += bytes;
                if path.starts_with(&cache) {
                    kinds.cache += bytes
                } else if path.starts_with(&library) {
                    kinds.conversations += bytes
                } else {
                    kinds.other += bytes
                }
            })
            .map_err(failed)?;
            Ok(DataReply::Listed(Box::new(Space {
                machine,
                at: jiff::Timestamp::now(),
                root: root.to_string_lossy().into_owned(),
                root_bytes: total,
                local: Some(LocalSpace {
                    available: fastctx_platform::space::available(&root).ok(),
                    library: kinds.conversations,
                    ..Default::default()
                }),
                kinds,
                conversations: Vec::new(),
                output_days: 0,
                output_retention: None,
                claude_logins: Vec::new(),
                unread: (unread.entries > 0).then_some(Unread { entries: unread.entries, first: unread.first }),
            })))
        })
        .await
    }
}
