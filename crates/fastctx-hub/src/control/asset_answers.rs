//! A device's asset request on its control connection: answered once its
//! turn at the hub's asset work comes; a stream's succession to be given
//! whole, once its device's turn comes as well (`assets::pace`), what it was
//! given counted once it is queued as it was made.

use std::sync::Arc;
use std::time::Instant;

use fastctx_net::wire::{Down, Told};
use fastctx_types::MachineName;
use fastctx_types::assets::{Push, Reply, Request};

use crate::Hub;
use crate::assets::pace;
use crate::assets::serve::{Room, Whole};
use crate::assets::work;
use crate::origin::Origin;
use crate::outq::Outq;

type Answered = (Result<Reply, String>, Vec<(MachineName, Push)>, Option<work::Turn>);

/// Answers the member's asset request `id`, and tells whom the answer gives
/// something to be told.
pub(super) async fn answer(hub: &Arc<Hub>, out: &Outq, origin: &Origin, id: u64, request: Request) {
    let by = Instant::now() + pace::WITHIN;
    let succession = pace::succession(&request);
    let again = succession.is_some().then(|| request.clone());
    // A succession given whole goes in parts here, if at all: one longer
    // than parts carry is refused before anything of it is made.
    let most = out.reads_parts().then_some(fastctx_net::wire::PARTS_AT_MOST);
    let Some((answer, pushes, work)) = asked(hub, out, origin, request, Whole::Waits, most, by).await else { return };
    let (answer, turn, pushes, work) = match (again, succession) {
        (Some(request), Some(asked_after)) if matches!(&answer, Err(why) if why == pace::WHOLE) => {
            drop(work);
            tell(hub, pushes);
            let waited = tokio::select! {
                turn = hub.assets.pace.turn(origin.key.as_bytes(), &asked_after, by) => turn,
                () = out.closed() => return,
            };
            match waited {
                Ok(turn) => {
                    let Some((answer, pushes, work)) = asked(hub, out, origin, request, Whole::Turned, most, by).await
                    else {
                        return;
                    };
                    (answer, Some(turn), pushes, work)
                }
                Err(why) => (Err(why), None, Vec::new(), None),
            }
        }
        _ => (answer, None, pushes, work),
    };
    let output = out.clone();
    fastctx_platform::task::blocking(move || {
        let _work = work;
        let (whole, unchanged) = (pace::whole(&answer), pace::unchanged(&answer));
        let answer = answer.map(|reply| Told::Assets { reply });
        if let Ok((bytes, as_made)) = output.answer(id, answer)
            && as_made
        {
            if unchanged {
                pace::told_unchanged();
            }
            if let (Some(facts), Some(turn)) = (whole, turn) {
                turn.gave(facts, bytes, Instant::now());
            }
        }
    })
    .await;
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
    most: Option<usize>,
    by: Instant,
) -> Option<Answered> {
    let kind = work::Kind::of(&request);
    let turn = tokio::select! {
        biased;
        () = out.closed() => return None,
        turn = hub.assets.work.turn_by(&origin.name, kind, by) => turn,
    };
    let turn = match turn {
        Ok(turn) => turn,
        Err(why) => return Some((Err(why), Vec::new(), None)),
    };
    let origin = origin.clone();
    let (answer, pushes, turn) = hub
        .blocking(move |hub| {
            turn.began();
            let (reply, pushes) = crate::assets::answering::answer(&hub, &origin, request, Room::Control, whole, most);
            (reply, pushes, turn)
        })
        .await;
    Some((answer, pushes, Some(turn)))
}

/// Tells each machine what an answer gave it to be told.
fn tell(hub: &Hub, pushes: Vec<(MachineName, Push)>) {
    for (machine, push) in pushes {
        hub.tell(&machine, Down::Assets { push });
    }
}
