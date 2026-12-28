//! Cancellable user reads. Short reads use the call's own cancellation on
//! capable peers. Older peers still expect a disposable data connection.

use crate::link::{CallFailure, Feed, Link};
use fastctx_types::remote::{RemoteCall, RemoteResult};
use fastctx_types::{AccountName, MachineName};
use std::sync::Arc;

pub async fn call(
    link: &Arc<Link>,
    machine: &MachineName,
    account: &AccountName,
    request: RemoteCall,
) -> Result<RemoteResult, CallFailure> {
    if link.control_read(machine, account, &request) {
        fastctx_platform::readings::counter("net.read.control").add(1);
        return Box::pin(link.call(machine, account, request.purpose(), request)).await;
    }
    fastctx_platform::readings::counter("net.read.stream").add(1);
    Box::pin(link.call_with_stream(machine, account, request.purpose(), request, feed())).await
}

pub fn feed() -> Feed {
    let feed: Feed = Box::new(|mut stream| {
        Box::pin(async move {
            stream.closed().await;
            Ok(())
        })
    });
    feed
}
