//! The account's profile, read and written for the pages that change a part
//! of it: the whole profile goes back each time, with what was not changed
//! as it was read.

use fastctx_client::World;
use fastctx_types::mcp::ProfileView;
use fastctx_types::profile::Profile;

use super::Who;

/// How many times a change is written again on the profile as another
/// device left it meanwhile.
const WRITES: usize = 3;

pub async fn read(world: &World, who: &Who) -> Result<ProfileView, String> {
    world.profile_read(Some(who.hub.clone()), Some(who.account.clone())).await.map_err(|error| error.to_string())
}

/// Reads the account's profile, makes `change` to it and writes it; where
/// it was written elsewhere meanwhile, the change is made again to what
/// stands now. The profile as it was written.
pub async fn change(world: &World, who: &Who, change: impl Fn(&mut Profile)) -> Result<ProfileView, String> {
    let mut why = String::new();
    for _ in 0..WRITES {
        let mut view = read(world, who).await?;
        change(&mut view.profile);
        let written = world.profile_write(Some(who.hub.clone()), Some(who.account.clone()), view.profile.clone()).await;
        match written {
            Ok(version) => {
                view.profile.version = version;
                return Ok(view);
            }
            Err(error) => {
                why = error.to_string();
                if !why.contains("the profile changed") {
                    break;
                }
            }
        }
    }
    Err(why)
}
