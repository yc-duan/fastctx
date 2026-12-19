//! Goal controls and a scoped live watch, shared by desktop and node-less devices.

use crate::{Error, Watching, World};
use fastctx_types::access::{HubAccount, Written};
use fastctx_types::goals::{Request, Updated, View};
use fastctx_types::session::{Happened, SessionChange, Watched};
use fastctx_types::{Call, Reply, ResidentId};

impl World {
    pub async fn goal(
        &self,
        resident: ResidentId,
        machine: Option<Written>,
        account: Option<HubAccount>,
        request: Request,
    ) -> Result<Updated, Error> {
        match self.ask(Call::Goal { resident, machine, account, request }).await? {
            Reply::Goal { updated } => Ok(*updated),
            other => Err(Error::Unexpected(format!("{other:?}"))),
        }
    }

    pub async fn watch_goal(
        &self,
        resident: ResidentId,
        machine: Option<Written>,
        account: Option<HubAccount>,
    ) -> Result<(GoalWatch, View), Error> {
        let Updated::Goal { view } = self.goal(resident.clone(), machine.clone(), account, Request::Read).await? else {
            return Err(Error::Unexpected("a goal read returned a mutation conflict".into()));
        };
        // The scoped watch starts with another snapshot, so a change
        // between this read and subscription is observed on the first next().
        let watch =
            GoalWatch { opening: Some((self.clone(), resident, machine)), watching: None, last: (*view).clone() };
        Ok((watch, *view))
    }

    async fn subscribe_goal(
        &self,
        resident: ResidentId,
        machine: Option<Written>,
        account: &HubAccount,
    ) -> Result<Watching, Error> {
        let watching = if let Some(device) = self.device() {
            Watching::device(device.watch(resident, machine, None, None, false, false, Some(account.clone())).await?)
        } else {
            self.local_watches
                .watch(
                    self,
                    fastctx_types::watching::local::Subscription {
                        resident,
                        machine,
                        composer: None,
                        documents: None,
                        held: None,
                        now: false,
                        live_only: false,
                        goal: Some(account.clone()),
                        collaboration: false,
                    },
                )
                .await?
        };
        Ok(watching)
    }
}

pub struct GoalWatch {
    opening: Option<(World, ResidentId, Option<Written>)>,
    watching: Option<Watching>,
    last: View,
}

impl GoalWatch {
    pub async fn next(&mut self) -> Result<Option<View>, Error> {
        if let Some((world, resident, machine)) = &self.opening {
            self.watching = Some(world.subscribe_goal(resident.clone(), machine.clone(), &self.last.account).await?);
            self.opening = None;
        }
        let watching = self.watching.as_mut().expect("a goal watch is open");
        while let Some(piece) = watching.next().await? {
            let Watched::Live { event, .. } = piece else { continue };
            let Happened::Changed { change: SessionChange::Goal { goal }, .. } = event.happened else { continue };
            if goal["world"] != true {
                continue;
            }
            let view: View =
                serde_json::from_value(goal["view"].clone()).map_err(|error| Error::Unexpected(error.to_string()))?;
            if view.account != self.last.account {
                return Err(Error::Unexpected("the goal watch returned another account's record".into()));
            }
            if view.version < self.last.version || view == self.last {
                continue;
            }
            self.last = view.clone();
            return Ok(Some(view));
        }
        Ok(None)
    }
}
