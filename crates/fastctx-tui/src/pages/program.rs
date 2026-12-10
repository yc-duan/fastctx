//! Local maintenance facts stay visible even when business IPC cannot answer.

use fastctx_types::renewal::{PathCommand, Status};

use crate::app::Ctx;
use crate::design::Role;
use crate::paint::Row;

pub fn rows(ctx: &Ctx, status: &Result<Status, String>, width: usize) -> Vec<Row> {
    let notes: Vec<String> = match status {
        Err(error) => vec![error.clone()],
        Ok(status) => status
            .commands
            .iter()
            .filter(|command| command.is_world != Some(true))
            .flat_map(|command| ctx.words.program_path(command))
            .collect(),
    };
    notes
        .into_iter()
        .flat_map(|note| crate::text::wrap_plain(&note, ctx.look.text(Role::Caution), width))
        .map(Row::new)
        .collect()
}

/// The same in short, for a page that is not about this machine: who finds
/// another fastctx than the World's, in one line, with where the rest is
/// said; what must not be run is still said whole.
pub fn brief(ctx: &Ctx, status: &Result<Status, String>, width: usize) -> Vec<Row> {
    let words = &ctx.words;
    let notes: Vec<String> = match status {
        Err(error) => vec![error.clone()],
        Ok(status) => {
            let others: Vec<&PathCommand> =
                status.commands.iter().filter(|command| command.is_world != Some(true)).collect();
            let mut notes = Vec::new();
            if !others.is_empty() {
                let who: Vec<&str> = others.iter().map(|command| words.program_lookup(command)).collect();
                notes.push(words.program_others(&who.join(words.listed())));
            }
            if others.iter().any(|command| command.legacy_unapply) {
                notes.push(words.program_unapply().to_string());
            }
            notes
        }
    };
    notes
        .into_iter()
        .flat_map(|note| crate::text::wrap_plain(&note, ctx.look.text(Role::Caution), width))
        .map(Row::new)
        .collect()
}

impl crate::words::Words {
    /// What finds a fastctx by a PATH: a kind of terminal, or a host.
    pub fn program_lookup(&self, command: &PathCommand) -> &'static str {
        use crate::words::Lang;
        match (self.lang, &command.lookup) {
            (Lang::Zh, fastctx_types::renewal::PathLookup::Windows) => "命令提示符",
            (Lang::En, fastctx_types::renewal::PathLookup::Windows) => "Command Prompt",
            (_, fastctx_types::renewal::PathLookup::Bash) => "Git Bash",
            (Lang::Zh, fastctx_types::renewal::PathLookup::Unix) => "终端",
            (Lang::En, fastctx_types::renewal::PathLookup::Unix) => "Terminal",
            (_, fastctx_types::renewal::PathLookup::Codex) => "Codex",
        }
    }

    /// Those that find another fastctx than the World's, in a line.
    pub fn program_others(&self, who: &str) -> String {
        match self.lang {
            crate::words::Lang::Zh => format!("{who} 使用的是另一份 fastctx，详见「机器」页"),
            crate::words::Lang::En => format!("{who}: another fastctx is found there; see Machines"),
        }
    }

    pub fn program_unapply(&self) -> &'static str {
        self.pick(
            "请勿运行旧版的 fastctx unapply：它会删除整个 .fastctx，包括世界的数据",
            "Don't run the old fastctx unapply: it deletes the whole .fastctx, World data included",
        )
    }

    /// What stands between the things of a list said in a line.
    pub fn listed(&self) -> &'static str {
        self.pick("、", ", ")
    }

    /// One PATH entry that is not this machine's World program: which
    /// terminal finds it, its version and where it is; and for the old
    /// release, that its unapply deletes the whole .fastctx.
    pub fn program_path(&self, command: &PathCommand) -> Vec<String> {
        use crate::words::Lang;
        let version = command.build.as_ref().map(|build| build.version.as_str()).unwrap_or("?");
        let place = command.executable.as_deref().unwrap_or(&command.path);
        let lookup = self.program_lookup(command);
        if command.is_world.is_none() {
            let why = command.error.as_deref().unwrap_or("?");
            return vec![match self.lang {
                Lang::Zh => format!("无法确认 {lookup} 使用的 fastctx：{}（{why}）", command.path),
                Lang::En => format!("Can't tell which fastctx {lookup} uses: {} ({why})", command.path),
            }];
        }
        let mut notes = vec![match self.lang {
            Lang::Zh => format!("{lookup} 使用的是另一份 fastctx（{version}）：{place}"),
            Lang::En => format!("{lookup} uses another fastctx ({version}): {place}"),
        }];
        if command.legacy_unapply {
            notes.push(self.program_unapply().to_string());
        }
        notes
    }
}
