//! Host integrations a data-preserving uninstall restores on installation.

use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Integration {
    pub host: Host,
    pub home: PathBuf,
    #[serde(default)]
    pub approved_limit: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files_only: bool,
}

/// Lists every recorded home without recovering, locking or changing files.
pub fn integrations(places: &Places) -> Result<Vec<Integration>, Error> {
    let snapshot = Snapshot::read(places.record())?;
    let records = homes::Records::read(&snapshot, places)?;
    let mut integrations = records.integrations();
    if let Some(pending) = crate::transaction::pending_record(&places.root)? {
        for integration in homes::Records::read(&pending, places)?.integrations() {
            if !integrations.contains(&integration) {
                integrations.push(integration);
            }
        }
    }
    let paths = match std::fs::read_dir(&places.root) {
        Ok(paths) => Some(paths),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(Error::Io(error.to_string())),
    };
    for path in paths.into_iter().flatten() {
        let entry = path.map_err(io("listing plugin receipts"))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("applied-claude-plugin")
            && name.ends_with(".json")
            && let Some(receipt) = load_plugin_record(&entry.path())?
            && let Some(settings) = receipt.settings_path
        {
            let home = settings.parent().ok_or_else(|| Error::Io("plugin settings have no home".into()))?;
            let integration =
                Integration { host: Host::Claude, home: home.to_path_buf(), approved_limit: None, files_only: false };
            if !integrations.contains(&integration) {
                integrations.push(integration);
            }
        }
    }
    if let Some(bytes) = Snapshot::read(places.root.join("config.toml"))?.bytes()
        && let Some(receipt) = legacy::Receipt::from_bytes(bytes)?
    {
        let home =
            Path::new(receipt.config_path()).parent().ok_or_else(|| Error::Io("legacy home is absent".into()))?;
        let integration = Integration {
            host: Host::Codex,
            home: home.to_path_buf(),
            approved_limit: None,
            files_only: !receipt.shell_enabled(),
        };
        if !integrations.contains(&integration) {
            integrations.push(integration);
        }
    }
    Ok(integrations)
}

fn path(root: &Path) -> PathBuf {
    root.join("uninstalled-hosts.json")
}

/// A configuration-only connection is identified separately from the two
/// host-specific receipts. Older installers can still read their own list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIntegration {
    pub name: String,
    pub home: PathBuf,
}

impl AgentIntegration {
    /// A partial uninstall can be opened by a release with additional
    /// adapters. Progress must follow the receipt, not its list position.
    pub fn id(&self) -> String {
        agents::record_id(&self.name, &self.home)
    }

    fn agent(&self) -> Result<&'static crate::agents::Agent, Error> {
        crate::agents::find(&self.name).ok_or_else(|| Error::Io(format!("no configuration adapter for {}", self.name)))
    }

    /// Withdraw only what the connection in this home owns.
    pub fn withdraw(&self, places: &Places) -> Result<Report, Error> {
        agent_unapply_expecting(places, self.agent()?, &self.home, None, None)
    }
}

fn agent_path(root: &Path) -> PathBuf {
    root.join("uninstalled-agents.json")
}

fn read_list<T: serde::de::DeserializeOwned>(file: &Path) -> Result<Vec<T>, Error> {
    match fastctx_platform::disk::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| Error::Io(format!("{}: {error}", file.display()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(Error::Io(error.to_string())),
    }
}

fn write_list<T: Serialize>(file: &Path, entries: &[T]) -> Result<(), Error> {
    if entries.is_empty() {
        return std::fs::remove_file(file).map_err(io("retiring withdrawn integrations"));
    }
    let bytes = serde_json::to_vec(entries).map_err(|error| Error::Io(error.to_string()))?;
    crate::disk::publish_private(file, &bytes).map_err(io("recording withdrawn integrations"))
}

fn remember<T: Clone + Eq + Serialize + serde::de::DeserializeOwned>(
    places: &Places,
    file: &Path,
    entries: &[T],
) -> Result<(), Error> {
    if entries.is_empty() {
        return Ok(());
    }
    let mut remembered = read_list::<T>(file)?;
    let before = remembered.len();
    for entry in entries {
        if !remembered.contains(entry) {
            remembered.push(entry.clone());
        }
    }
    if remembered.len() == before {
        return Ok(());
    }
    crate::disk::ensure_private_dir(&places.root).map_err(io("preparing uninstall recovery"))?;
    write_list(file, &remembered)
}

/// Records the complete intent before withdrawing the first integration.
pub fn remember_withdrawn(places: &Places, integrations: &[Integration]) -> Result<(), Error> {
    remember(places, &path(&places.root), integrations)
}

pub fn remember_agents(places: &Places, agents: &[AgentIntegration]) -> Result<(), Error> {
    remember(places, &agent_path(&places.root), agents)
}

pub fn read_withdrawn(places: &Places) -> Result<Vec<Integration>, Error> {
    read_list(&path(&places.root))
}

fn restore<T: Serialize + serde::de::DeserializeOwned>(
    file: &Path,
    result: &mut Report,
    apply_one: impl Fn(&T) -> Result<Report, Error>,
) -> Result<(), Error> {
    let entries = read_list::<T>(file)?;
    for (index, entry) in entries.iter().enumerate() {
        let report = apply_one(entry)?;
        if !report.leftovers.is_empty() || !report.notices.is_empty() {
            return Err(Error::Io(format!("restoring integrations: {:?}; {:?}", report.notices, report.leftovers)));
        }
        result.changed.extend(report.changed);
        result.messages.extend(report.messages);
        result.commands.extend(report.commands);
        result.preserved.extend(report.preserved);
        result.tools.extend(report.tools);
        write_list(file, &entries[index + 1..])?;
    }
    Ok(())
}

/// Restores only the homes withdrawn by a preserving uninstall. Successful
/// entries retire individually; an interruption can repeat the remaining ones.
pub fn restore_withdrawn(places: &Places) -> Result<Report, Error> {
    let mut result = Report::default();
    restore(&path(&places.root), &mut result, |integration: &Integration| {
        let selected = places.at_home(integration.host, &integration.home)?;
        if integration.files_only {
            if integration.host != Host::Codex {
                return Err(Error::Io("invalid file-only integration".into()));
            }
            return apply_made(
                &selected,
                Host::Codex.only(),
                Approval::Require,
                Edits::Keep,
                None,
                None,
                Purpose::RestoreFiles,
            );
        }
        let approval = if integration.host == Host::Codex && integration.approved_limit.is_some() {
            let config = fastctx_platform::disk::read_to_string(selected.codex_home.join("config.toml"))
                .map_err(io("checking the original approved Codex limit"))?;
            let config: toml::Table =
                config.parse().map_err(|_| Error::Io("the Codex configuration cannot be read".into()))?;
            if config.get("tool_output_token_limit").and_then(toml::Value::as_integer) == integration.approved_limit {
                Approval::RaiseOutputLimit
            } else {
                Approval::Require
            }
        } else {
            Approval::Require
        };
        apply(&selected, integration.host.only(), approval)
    })?;
    restore(&agent_path(&places.root), &mut result, |integration: &AgentIntegration| {
        agent_apply_expecting(places, integration.agent()?, &integration.home, false, None, None)
    })?;
    Ok(result)
}
