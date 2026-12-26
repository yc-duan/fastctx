//! Conditions checked both at discovery and immediately before use.

pub(super) fn application(app: &str) -> &str {
    app.rsplit(['\\', '/']).next().unwrap_or("").trim()
}

pub(super) fn permitted_app(app: &str) -> bool {
    let name = application(app).to_ascii_lowercase();
    let blocked = [
        "fastctx",
        "codex",
        "chatgpt",
        "openai.",
        "powershell",
        "windowsterminal",
        "1password",
        "bitwarden",
        "keepass",
        "lastpass",
        "passwordmanager",
        "credentialui",
        "sechealth",
        "securityhealth",
        "windowsdefender",
        "systemsettings",
        "smartscreen",
        "conemu",
        "wezterm",
        "alacritty",
        "mintty",
        "mobaxterm",
        "wsl.",
        "conhost",
        "pwsh.",
        "cmd.",
        "wt.exe",
        "putty",
        "logonui",
        "applicationframehost",
        "taskmgr",
        "regedit",
        "lockapp",
        "consent.exe",
        "mshta",
        "rundll32",
        "wscript",
        "cscript",
        "bash.exe",
        "ssh.exe",
        "msiexec",
        "windowssecurity",
        "credential",
        "ms-settings",
        "terminal",
    ];
    !name.is_empty()
        && app.len() <= 2048
        && !app.chars().any(|ch| ch.is_control() || matches!(ch, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && !blocked.iter().any(|key| name.contains(key))
}

pub(super) fn allowed(app: &str, title: &str) -> bool {
    if !permitted_app(app) || title.chars().count() > 400 {
        return false;
    }
    let title = title.to_lowercase();
    !matches!(title.trim(), "" | "run" | "运行" | "windows terminal")
        && !BLOCKED_TITLES.iter().any(|key| title.contains(key))
}

pub(super) const BLOCKED_TITLES: &[&str] = &[
    "windows security",
    "windows 安全",
    "windows powershell",
    "命令提示符",
    "command prompt",
    "密码管理",
    "password manager",
    "登录",
    "登入",
    "sign in",
    "login",
    "log-in",
    "log in",
    "two-factor",
    "authentication",
    "身份验证",
    "任务管理器",
    "用户账户控制",
    "chatgpt",
    "codex",
    "终端 -",
    "terminal -",
    "windows defender",
    "验证码",
    "security settings",
    "隐私和安全",
    "privacy and security",
    "enter password",
    "输入密码",
    "安全验证",
    "account recovery",
    "恢复密钥",
    "wallet unlock",
    "unlock vault",
];
