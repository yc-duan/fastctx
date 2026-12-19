//! A receiver can disappear between renaming the completed bytes and
//! registering them. Only a staged receipt and a conditional tombstone
//! together let the receiver retire that upload.

use super::{Attachment, Failure, Node, Path, failure, originals};
use fastctx_net::link::Link;
use fastctx_types::account_records::{Request, Response};
use fastctx_types::storage::{FILE_KIND, Original};

pub(super) const STAGED: &str = "registering.json";

pub(super) fn stage(path: &Path, file: &Attachment) -> Result<(), Failure> {
    if file.original.is_some() {
        fastctx_platform::publish(
            &path.with_file_name(STAGED),
            &serde_json::to_vec(file).map_err(failure)?,
            fastctx_platform::Permissions::Private,
        )
        .map_err(failure)?;
    }
    Ok(())
}

/// The caller still holds the upload lock. A missed removal can be
/// completed on the next confirmed directory read.
pub(super) async fn confirmed(node: &Node, key: &Original) {
    let path = originals::directory(node, key).join(STAGED);
    if let Err(error) = fastctx_platform::task::blocking(move || fastctx_platform::disk::remove_file(path)).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        node.log.line(format_args!("clearing a file registration marker: {error}"));
    }
}

pub(super) async fn retire(link: &Link, key: &Original) -> Result<(), Failure> {
    let request = Request::Delete { kind: FILE_KIND.into(), key: key.id.to_string(), expected: None };
    match link.account_records(&key.account.account, request).await.map_err(failure)? {
        Response::Written { metadata }
            if metadata.deleted && metadata.kind == FILE_KIND && metadata.key == key.id.as_str() =>
        {
            Ok(())
        }
        Response::Conflict { .. } => Err(failure("the file was registered while it was being checked")),
        _ => Err(failure("the hub did not retire the interrupted upload")),
    }
}
