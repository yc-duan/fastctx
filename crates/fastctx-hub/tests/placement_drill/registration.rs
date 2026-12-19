//! The new computer and the device driving it receive separate hub views.
use super::*;

pub(super) async fn add_login(world: &World, on: &str, agent: &AgentName, home: &Path) -> Result<()> {
    // Wait for the computer to be selectable on the device. A local node
    // answering its own IPC says nothing about delivery to another client.
    let visible = async {
        let mut views = world.watch_world().await?;
        loop {
            let view = views.next().await?;
            if view
                .nodes
                .hubs
                .iter()
                .flat_map(|hub| &hub.machines)
                .any(|node| node.name.as_str() == on && node.online == Some(true))
            {
                return Ok::<(), anyhow::Error>(());
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(30), visible)
        .await
        .with_context(|| format!("the device never saw {on} online"))??;
    world
        .add_agent_login(on.parse()?, agent.clone(), home.to_path_buf())
        .await
        .with_context(|| format!("adding the mock {agent} login on {on}"))?;
    Ok(())
}
