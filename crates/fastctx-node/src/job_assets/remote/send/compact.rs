//! A compact read grants no release of the executor's log. The owner
//! makes a separate, idempotent confirmation once its archive is durable.

use super::{Arc, Asker, Caller, Capture, Failure, Node, Path, Receipt, authorized, blocking, failure, open, record};
use crate::job_assets::remote::SMALL;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fastctx_types::{remote::RemoteReply, run::OutputStep};
use std::io::Read;

pub(crate) async fn serve_compact(
    node: &Arc<Node>,
    who: &Asker,
    caller: &Caller,
    capture: Capture,
    step: OutputStep,
) -> Result<RemoteReply, Failure> {
    let (node, who, caller) = (node.clone(), who.clone(), caller.clone());
    blocking(move || {
        let local = open(&node, &who, &caller, &capture, false)?;
        let may = || authorized(&node, &who, &caller);
        if !may() {
            return Err(Failure::refused("job output access ended"));
        }
        let job = local.job;
        let split = job.stderr.is_some() || job.on.is_some();
        match step {
            OutputStep::Read { held } => {
                if split || capture.output.size > SMALL || fastctx_types::json_size(&job).map_err(failure)? > 48 * 1024
                {
                    return Ok(RemoteReply::ShortOutput { job: None, data: None });
                }
                let data = if held {
                    None
                } else {
                    let mut bytes = Vec::with_capacity(capture.output.size as usize);
                    let file = fastctx_platform::disk::open(Path::new(&job.output)).map_err(failure)?;
                    file.take(SMALL + 1).read_to_end(&mut bytes).map_err(failure)?;
                    if bytes.len() as u64 != capture.output.size
                        || fastctx_hands::files::content_hash(&bytes) != capture.output.sha256
                    {
                        return Err(failure("the job output changed after capture"));
                    }
                    Some(STANDARD.encode(bytes))
                };
                if !may() {
                    return Err(Failure::refused("job output access ended"));
                }
                Ok(RemoteReply::ShortOutput { job: Some(Box::new(job)), data })
            }
            OutputStep::Confirm => {
                if split {
                    return Err(Failure::refused("a split output requires both receipts"));
                }
                record(&local.path, local._held, &Receipt::new(&capture, None))?;
                Ok(RemoteReply::Set)
            }
        }
    })
    .await
}
