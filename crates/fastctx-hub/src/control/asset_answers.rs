//! A device's asset request on its control connection: answered once its
//! turn at the hub's asset work comes; a stream's succession to be given
//! whole, once its device's turn comes as well (`assets::pace`), what it was
//! given counted once it is on its way.

use std::sync::Arc;
use std::time::Instant;

use fastctx_net::wire::{Down, Told};
use fastctx_types::MachineName;
use fastctx_types::assets::{Push, Reply, Request};

use crate::assets::pace;
use crate::assets::serve::{Room, Whole};
use crate::origin::Origin;
use crate::outq::Outq;
use crate::{Hub, Out};

type Answered = (Result<Reply, String>, Vec<(MachineName, Push)>);

/// Answers the member's asset request `id`, and tells whom the answer gives
/// something to be told.
pub(super) async fn answer(hub: &Arc<Hub>, out: &Outq, origin: &Origin, id: u64, request: Request) {
    let by = Instant::now() + pace::WITHIN;
    let succession = pace::succession(&request);
    let again = succession.is_some().then(|| request.clone());
    let Some((answer, pushes)) = asked(hub, out, origin, request, Whole::Waits, by).await else { return };
    let (answer, turn, pushes) = match (again, succession) {
        (Some(request), Some((scope, stream))) if matches!(&answer, Err(why) if why == pace::WHOLE) => {
            tell(hub, pushes);
            let waited = tokio::select! {
                turn = hub.assets.pace.turn(origin.key.as_bytes(), &scope, &stream, by) => turn,
                () = out.closed() => return,
            };
            match waited {
                Ok(turn) => {
                    let Some((answer, pushes)) = asked(hub, out, origin, request, Whole::Turned, by).await else {
                        return;
                    };
                    (answer, Some(turn), pushes)
                }
                Err(why) => (Err(why), None, Vec::new()),
            }
        }
        _ => (answer, None, pushes),
    };
    let whole = pace::whole(&answer);
    let answer = answer.map(|reply| Told::Assets { reply });
    if let Ok(bytes) = out.send_counted(Out::Frame(Down::Told { id, answer }))
        && let (Some(facts), Some(turn)) = (whole, turn)
    {
        turn.gave(facts, bytes);
    }
    tell(hub, pushes);
}

/// Answers `request` once the member's turn at the hub's asset work comes,
/// by `by` at the latest: none where the member left before. It waits its
/// turn taking no thread meanwhile; its member gone by then, nobody hears
/// the answer and none is made.
async fn asked(
    hub: &Arc<Hub>,
    out: &Outq,
    origin: &Origin,
    request: Request,
    whole: Whole,
    by: Instant,
) -> Option<Answered> {
    let turn = tokio::select! {
        turn = hub.assets.work.turn_by(&origin.name, by) => turn,
        () = out.closed() => return None,
    };
    let _turn = match turn {
        Ok(turn) => turn,
        Err(why) => return Some((Err(why), Vec::new())),
    };
    let origin = origin.clone();
    Some(hub.blocking(move |hub| crate::assets::answering::answer(&hub, &origin, request, Room::Control, whole)).await)
}

/// Tells each machine what an answer gave it to be told.
fn tell(hub: &Hub, pushes: Vec<(MachineName, Push)>) {
    for (machine, push) in pushes {
        hub.tell(&machine, Down::Assets { push });
    }
}
