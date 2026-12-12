//! An unrelated computer signs in once and then reconnects without ever
//! asking for a replica. Observe each edge at every measured machine.
use super::*;
use fastctx_net::data::Stream;
use fastctx_net::link::{BoxFuture, Caller, Link, Node};
use fastctx_net::message::LetterId;
use fastctx_net::wire::{Forgetting, Forgot};
use fastctx_types::access::{Purpose, TownId};
use fastctx_types::ipc::Failure;
use fastctx_types::remote::{Letter, RemoteCall, RemoteResult};
use std::sync::Arc;

struct Idle;

impl Node for Idle {
    fn answering(&self, _: &RemoteCall) -> Result<Option<Box<dyn Send>>, Failure> {
        Ok(None)
    }

    fn call(&self, _: Caller, _: RemoteCall, _: Option<Stream>) -> BoxFuture<RemoteResult> {
        Box::pin(async { Err(Failure::new("this computer is idle")) })
    }

    fn letter(&self, _: Caller, _: Purpose, _: LetterId, _: Letter) -> BoxFuture<std::io::Result<Result<(), String>>> {
        Box::pin(async { Ok(Ok(())) })
    }

    fn forget(&self, _: Forgetting) -> BoxFuture<Forgot> {
        Box::pin(async { Forgot::Done })
    }

    fn ledger_changed(&self, _: Option<TownId>) {}
    fn log(&self, line: String) {
        println!("VISITOR {line}");
    }
}

pub(super) struct Visitor {
    root: PathBuf,
    membership: Membership,
    key: SecretKey,
}

impl Visitor {
    pub(super) async fn join(base: &Path, listen: SocketAddr) -> Result<Self> {
        let key = SecretKey::generate()?;
        let kind = MemberKind::Computer;
        let device = login::Device { name: machine("traffic-visitor"), key: &key, kind, register: true };
        let joined = login::with_password(&[listen], &name("owner"), PASS, device).await.map_err(anyhow::Error::msg)?;
        let membership = Membership {
            id: joined.hub,
            hub_name: joined.hub_name,
            name: joined.name,
            addresses: vec![listen],
            cert: joined.cert,
            kind,
            relays: joined.relays,
        };
        Ok(Self { root: base.join("visitor"), membership, key })
    }

    async fn seen(&self, roots: &[PathBuf], online: bool) -> Result<()> {
        for root in roots {
            let observer = World::new(WorldDir::under(root), Peer::Command { resident: None, session: None });
            let wanted = &self.membership.name;
            let began = std::time::Instant::now();
            loop {
                let view = observer.accounts().await?;
                if view.hubs.iter().flat_map(|hub| &hub.members).any(|m| &m.name == wanted && m.online == online) {
                    break;
                }
                anyhow::ensure!(
                    began.elapsed() < Duration::from_secs(20),
                    "{} did not see {wanted} online={online}",
                    root.display()
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        Ok(())
    }

    pub(super) async fn visit(&self, roots: &[PathBuf]) -> Result<()> {
        let link = Link::start(
            NetDir::new(self.root.clone()),
            self.membership.clone(),
            SecretKey::from_seed(&self.key.seed()),
            Arc::new(Idle),
        )?;
        self.seen(roots, true).await?;
        link.stop();
        self.seen(roots, false).await?;
        anyhow::ensure!(!link.failed(), "the visitor's link failed");
        Ok(())
    }
}
