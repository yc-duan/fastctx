//! The extension speaks as its local user. Prefer an existing node, then
//! the stable kernel; only a fresh user needs the copy beside this bridge.

use fastctx_client::{Client, World};
pub use fastctx_types::device::ConnectionState as State;
use fastctx_types::{device::ConnectionMode, ipc::Peer};
use std::path::PathBuf;

#[derive(Clone)]
pub(crate) struct Connection {
    world: World,
    program: PathBuf,
}

fn person() -> Peer {
    Peer::Command { resident: None, session: None }
}

fn check_removal(root: &std::path::Path) -> Result<(), String> {
    match crate::restore::pending(root)? {
        None => Ok(()),
        Some(true) => Err("LOCAL_INSTALLATION_REMOVED:erase".into()),
        Some(false) => Err("LOCAL_INSTALLATION_REMOVED:keep".into()),
    }
}

impl Connection {
    pub(crate) fn open() -> Result<Self, String> {
        fastctx_client::window::use_window_lifetime().map_err(|e| e.to_string())?;
        let root = fastctx_platform::fastctx_root().map_err(|e| e.to_string())?;
        check_removal(&root)?;
        let program = fastctx_install::executable::installed_path(&root);
        let world = World::here_keeping().map_err(|e| e.to_string())?.starting_node_from(program.clone());
        Ok(Self { world, program })
    }

    pub(crate) async fn connect(&self) -> Result<Client, String> {
        let launcher = if self.program.is_file() || self.world.dir().node_service().exists() {
            self.program.clone()
        } else {
            crate::setup::carried().ok_or("The extension is missing its platform kernel.")?
        };
        Client::connect_or_start_with(self.world.dir(), person(), Some(&launcher)).await.map_err(|e| e.to_string())
    }

    pub(crate) async fn reconnect(&self) -> Result<Client, String> {
        let root = self.world.dir().path().parent().ok_or("Invalid Fastctx location.")?;
        check_removal(root)?;
        if !self.program.try_exists().map_err(|e| e.to_string())? {
            return Err("LOCAL_INSTALLATION_REMOVED".into());
        }
        self.connect().await
    }

    pub(crate) fn world(&self) -> World {
        self.world.clone()
    }

    pub(crate) fn state(&self) -> State {
        State { mode: ConnectionMode::Local, device: None }
    }

    pub(crate) fn local_program(&self) -> Result<PathBuf, String> {
        if !self.program.is_file() {
            return Err("This computer has no stable Fastctx program yet.".into());
        }
        Ok(self.program.clone())
    }

    pub(crate) fn local_world(&self) -> Result<World, String> {
        Ok(self.world())
    }

    pub(crate) fn cache(&self) -> Result<PathBuf, String> {
        self.world
            .cache()
            .map(|cache| cache.root().join("editor"))
            .ok_or_else(|| "Cannot open the editor cache.".into())
    }

    pub(crate) fn status(&self, client: &Client) -> serde_json::Value {
        let lifetime = client.node_lifetime.as_deref();
        let service = self.world.dir().node_service().is_file() || lifetime.is_some_and(|l| l.supervised);
        let window = !service && lifetime.is_some_and(|l| l.starter.as_ref().is_some_and(|s| s.window));
        serde_json::json!({
            "protocol": 1,
            "version": env!("CARGO_PKG_VERSION"),
            "node": client.node_version,
            "machine": client.machine,
            "window": window,
            "service": service,
            "pid": lifetime.map(|l| l.process.pid),
            "program": self.program,
        })
    }
}
