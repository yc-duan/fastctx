//! Resolve the current official package every time a desktop is opened.
//! The persistent login is checked by Codex itself. The short-lived MCP
//! client never receives it, nor inherits the user's other tool servers.

use super::super::launch;
use fastctx_platform::{Child, desktop};
use fastctx_types::desktop::Issue;
use serde_json::{Value, json};
use std::os::windows::process::CommandExt as _;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub(super) struct App {
    cli: PathBuf,
    home: PathBuf,
    tools: toml::Value,
}

fn package() -> Result<PathBuf, Issue> {
    fastctx_platform::packages::installed("OpenAI.Codex_2p2nqsd0c76g0")
        .map_err(|_| Issue::Unavailable)?
        .into_iter()
        .find(|path| {
            path.is_absolute()
                && path.join("app/resources/codex.exe").is_file()
                && path.join("app/ChatGPT.exe").is_file()
                && path
                    .file_name()
                    .and_then(|p| p.to_str())
                    .is_some_and(|name| name.starts_with("OpenAI.Codex_") && name.ends_with("__2p2nqsd0c76g0"))
        })
        .map(|path| path.join("app/resources"))
        .ok_or(Issue::NotInstalled)
}

fn enabled(config: &toml::Table) -> bool {
    config.get("features").and_then(|f| f.get("computer_use")).and_then(toml::Value::as_bool) != Some(false)
        && config
            .get("plugins")
            .and_then(|p| p.get("computer-use@openai-bundled"))
            .and_then(|p| p.get("enabled"))
            .and_then(toml::Value::as_bool)
            == Some(true)
}

impl App {
    pub(super) fn current() -> Result<Self, Issue> {
        if !desktop::unlocked() {
            return Err(Issue::Locked);
        }
        let cli = package()?.join("codex.exe");
        let user = fastctx_platform::user_home().map_err(|_| Issue::Unavailable)?;
        let home = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .filter(|v| v.is_absolute())
            .unwrap_or_else(|| user.join(".codex"));
        Self::login(&cli, &user, &home)?;
        if !desktop::running("ChatGPT.exe") {
            return Err(Issue::StartApp);
        }
        let config = launch::read_config(&home).map_err(|_| Issue::Enable)?;
        if !enabled(&config) {
            return Err(Issue::Enable);
        }
        let tools = config.get("mcp_servers").and_then(|s| s.get("node_repl")).ok_or(Issue::Enable)?;
        if tools.get("enabled").and_then(toml::Value::as_bool) == Some(false) {
            return Err(Issue::Enable);
        }
        let app = Self { cli, home, tools: tools.clone() };
        app.validate()?;
        Ok(app)
    }

    fn login(cli: &Path, user: &Path, home: &Path) -> Result<(), Issue> {
        let mut status = Command::new(cli);
        status
            .args(["login", "status"])
            .env_remove("CODEX_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .env_remove("CODEX_ACCESS_TOKEN")
            .current_dir(user)
            .env("CODEX_HOME", home)
            .creation_flags(0x08000000);
        let check = fastctx_platform::bounded::status(status, "the desktop login check", Duration::from_secs(6))
            .map_err(|_| Issue::Unavailable)?;
        // The official client can sign in with a subscription or an API
        // key. Never infer feature access from its human-readable output.
        if !check.success() {
            return Err(Issue::SignIn);
        }
        Ok(())
    }

    pub(super) fn signed_in(&self) -> Result<(), Issue> {
        let user = fastctx_platform::user_home().map_err(|_| Issue::Unavailable)?;
        Self::login(&self.cli, &user, &self.home)
    }

    fn validate(&self) -> Result<(), Issue> {
        let env = self.tools.get("env").ok_or(Issue::Enable)?;
        let configured = |name: &str| env.get(name).and_then(toml::Value::as_str).ok_or(Issue::Enable);
        let services =
            serde_json::from_str::<Value>(configured("NODE_REPL_TRUSTED_SERVICES")?).map_err(|_| Issue::Enable)?;
        if services["sky"] != "@oai/sky/service" {
            return Err(Issue::Enable);
        }
        if Path::new(configured("CODEX_CLI_PATH")?) != self.cli {
            return Err(Issue::StartApp);
        }
        let node = self.cli.parent().ok_or(Issue::NotInstalled)?.join("cua_node/bin");
        if self.tools.get("command").and_then(toml::Value::as_str).map(Path::new) != Some(&node.join("node_repl.exe"))
            || Path::new(configured("NODE_REPL_NODE_PATH")?) != node.join("node.exe")
            || !node.join("node_repl.exe").is_file()
            || !node.join("node.exe").is_file()
        {
            return Err(Issue::StartApp);
        }
        Ok(())
    }

    pub(super) fn valid(&self) -> bool {
        desktop::running("ChatGPT.exe")
            && self.cli.is_file()
            && launch::read_config(&self.home).is_ok_and(|config| {
                config.get("mcp_servers").and_then(|m| m.get("node_repl")) == Some(&self.tools) && enabled(&config)
            })
    }

    pub(super) fn launch(&self, work: &Path) -> Result<(Child, Value), Issue> {
        let node = self.cli.parent().ok_or(Issue::NotInstalled)?.join("cua_node/bin");
        let modules = node.join("node_modules");
        let home = work.join("codex");
        fastctx_platform::ensure_private_dir(&home).map_err(|_| Issue::Unavailable)?;
        std::fs::write(
            home.join("config.toml"),
            r#"cli_auth_credentials_store = "ephemeral"
check_for_update_on_startup = false
project_doc_max_bytes = 0
[features]
plugins = false
apps = false
shell_tool = false
[analytics]
enabled = false
"#,
        )
        .map_err(|_| Issue::Unavailable)?;
        let mut tools_env = json!({
            "CODEX_HOME":home,"CODEX_CLI_PATH":self.cli,
            "NODE_REPL_NODE_MODULE_DIRS":modules,"NODE_REPL_NODE_PATH":node.join("node.exe"),
            "NODE_REPL_TRUSTED_CODE_PATHS":format!("{};{}",home.display(),modules.display()),
            "NODE_REPL_TRUSTED_SERVICES":json!({"sky":"@oai/sky/service"}).to_string()
        });
        let env = self.tools.get("env").ok_or(Issue::Enable)?;
        for name in [
            "NODE_REPL_NATIVE_PIPE_CONNECT_TIMEOUT_MS",
            "BROWSER_USE_CODEX_APP_BUILD_FLAVOR",
            "BROWSER_USE_CODEX_APP_VERSION",
            "NODE_REPL_INSTRUCTIONS_USE_CASE_COMPUTER_USE",
            "NODE_REPL_LAZY_TRUSTED_WORKER",
            "NODE_REPL_UNTRUSTED_ENV_ALLOWLIST",
            "SKY_CUA_NATIVE_PIPE",
            "SKY_CUA_NATIVE_PIPE_DIRECTORY",
        ] {
            if let Some(value) = env.get(name).and_then(toml::Value::as_str) {
                tools_env[name] =
                    value.replace(self.home.to_string_lossy().as_ref(), home.to_string_lossy().as_ref()).into();
            }
        }
        let config = json!({"mcp_servers":{"node_repl":{
            "command":node.join("node_repl.exe"),"args":[],"env":tools_env,"startup_timeout_sec":18,
            "tool_timeout_sec":30
        }}});
        let mut vars = Vec::<(OsString, OsString)>::new();
        for key in [
            "SystemRoot",
            "WINDIR",
            "SystemDrive",
            "ComSpec",
            "PATHEXT",
            "NUMBER_OF_PROCESSORS",
            "PROCESSOR_ARCHITECTURE",
            "OS",
            "USERNAME",
            "COMPUTERNAME",
            "ProgramData",
            "ProgramFiles",
            "ProgramFiles(x86)",
        ] {
            if let Some(value) = std::env::var_os(key) {
                vars.push((key.into(), value));
            }
        }
        for (k, name) in [
            ("USERPROFILE", "user"),
            ("HOME", "user"),
            ("APPDATA", "user/roaming"),
            ("LOCALAPPDATA", "user/local"),
            ("CODEX_HOME", "codex"),
            ("XDG_CONFIG_HOME", "xdg"),
            ("TEMP", "tmp"),
            ("TMP", "tmp"),
        ] {
            let dir = work.join(name);
            fastctx_platform::ensure_private_dir(&dir).map_err(|_| Issue::Unavailable)?;
            vars.push((k.into(), dir.into_os_string()));
        }
        let system = PathBuf::from(std::env::var_os("SystemRoot").ok_or(Issue::Unavailable)?);
        vars.push((
            "PATH".into(),
            std::env::join_paths([system.join("System32"), system]).map_err(|_| Issue::Unavailable)?,
        ));
        let child =
            Child::spawn(&self.cli, &["app-server".as_ref(), "--listen".as_ref(), "stdio://".as_ref()], work, &vars)
                .map_err(|_| Issue::Unavailable)?;
        Ok((child, config))
    }
}
