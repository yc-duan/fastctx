//! An account's configuration, available only where work for it is admitted.

use fastctx_types::AccountName;
use fastctx_types::mcp::ProfileView;
use fastctx_types::profile::Profile;

use super::Link;
use crate::wire::{Change, Question, Told};

impl Link {
    pub fn profile_read(&self, account: &AccountName) -> Result<ProfileView, String> {
        let view = self.view();
        if !view.may_act_for(account, &view.me) {
            return Err(format!("this device does not work for account {account}"));
        }
        let found = view.account(account).ok_or_else(|| format!("there is no account {account}"))?;
        Ok(ProfileView {
            hub: self.hub_name(),
            account: account.clone(),
            profile: found.profile.clone().unwrap_or_default(),
            kept: view.profiles,
            families: view.family_prompts,
            antigravity_preferences: view.antigravity_preferences,
        })
    }

    pub async fn profile_write(&self, account: &AccountName, mut profile: Profile) -> Result<u64, String> {
        let current = self.profile_read(account)?;
        if !current.kept {
            return Err(format!("upgrade hub {} to use user-level configuration", self.hub_name()));
        }
        if profile.prompts.is_some() && !current.families && profile.prompts != current.profile.prompts {
            return Err(format!("upgrade hub {} to give each family a prompt of its own", self.hub_name()));
        }
        if profile.antigravity.is_none() {
            profile.antigravity = current.profile.antigravity;
        } else if !current.antigravity_preferences && profile.antigravity != current.profile.antigravity {
            return Err(format!("upgrade hub {} to set Antigravity defaults", self.hub_name()));
        }
        profile.subagents = current.profile.subagents;
        profile.memory = current.profile.memory;
        profile.layer = current.profile.layer;
        if profile.prompts.is_none() {
            profile.prompts = current.profile.prompts;
        }
        profile.validate()?;
        let confirmed = profile.clone();
        let told =
            self.inner.ask(Question::Manage { account: account.clone(), change: Change::Profile { profile } }).await?;
        let Told::ProfileWritten { version } = told else {
            return Err("the hub answered the profile write with something else".into());
        };
        self.confirm_profile(account, confirmed, version).await?;
        Ok(version)
    }

    pub(super) async fn confirm_profile(
        &self,
        account: &AccountName,
        mut confirmed: Profile,
        version: u64,
    ) -> Result<(), String> {
        confirmed.version = version;
        {
            let _one = self.inner.refreshing.lock().await;
            let _publishing = self.inner.publishing_view.lock();
            let mut view = (*self.view()).clone();
            if !view.may_act_for(account, &view.me) {
                return Err(format!(
                    "the hub committed profile version {version}, but this device no longer works for {account}"
                ));
            }
            let found =
                view.directory.accounts.iter_mut().find(|found| found.name == *account).ok_or_else(|| {
                    format!("the hub committed profile version {version}, but the account left the view")
                })?;
            if found.profile.as_ref().is_none_or(|current| current.version < version) {
                std::sync::Arc::make_mut(found).profile = Some(confirmed);
                // Put in the view held now under the view's publishing, so a
                // change the hub told meanwhile is not lost to this copy.
                *self.inner.view.lock() = std::sync::Arc::new(view);
                self.inner.keep_view();
            }
        }
        self.inner.node.directory_changed();
        Ok(())
    }
    /// The account's subagents made `subagents` whole, over the profile's
    /// version `version`; the version it is at then.
    pub async fn profile_subagents_set(
        &self,
        account: &AccountName,
        version: u64,
        subagents: fastctx_types::profile::Subagents,
    ) -> Result<u64, String> {
        let current = self.profile_read(account)?;
        if !self.view().subagents {
            return Err(format!("upgrade hub {} to configure Claude subagents", self.hub_name()));
        }
        if version != current.profile.version {
            return Err(format!(
                "the profile changed: version {version} was read, current version is {}",
                current.profile.version
            ));
        }
        subagents.validate()?;
        let told = self
            .inner
            .ask(Question::Manage {
                account: account.clone(),
                change: Change::Subagents { version, subagents: Some(subagents.clone()) },
            })
            .await?;
        let Told::ProfileWritten { version } = told else {
            return Err("the hub did not confirm the subagent change".into());
        };
        let mut profile = current.profile;
        profile.subagents = Some(subagents);
        self.confirm_profile(account, profile, version).await?;
        Ok(version)
    }

    pub async fn profile_subagents(
        &self,
        account: &AccountName,
        operation: fastctx_types::profile::SubagentOperation,
    ) -> Result<fastctx_types::profile::SubagentView, String> {
        use fastctx_types::profile::{SubagentOperation, SubagentView};
        let current = self.profile_read(account)?;
        let mut configuration = current.profile.subagents.clone().unwrap_or_default();
        if let Some(version) = operation.version() {
            if !self.view().subagents {
                return Err(format!("upgrade hub {} to configure Claude subagents", self.hub_name()));
            }
            if version != current.profile.version {
                return Err(format!(
                    "the profile changed: version {version} was read, current version is {}",
                    current.profile.version
                ));
            }
            configuration.change(&operation)?;
            let subagents = (!matches!(operation, SubagentOperation::Reset { .. })).then_some(configuration);
            let told = self
                .inner
                .ask(Question::Manage {
                    account: account.clone(),
                    change: Change::Subagents { version, subagents: subagents.clone() },
                })
                .await?;
            let Told::ProfileWritten { version } = told else {
                return Err("the hub did not confirm the subagent change".into());
            };
            let mut profile = current.profile;
            profile.subagents = subagents;
            self.confirm_profile(account, profile, version).await?;
        }
        let current = self.profile_read(account)?;
        Ok(SubagentView {
            hub: current.hub,
            account: current.account,
            supported: self.view().subagents,
            version: current.profile.version,
            configured: current.profile.subagents.is_some(),
            configuration: current.profile.subagents.unwrap_or_default(),
        })
    }
}
