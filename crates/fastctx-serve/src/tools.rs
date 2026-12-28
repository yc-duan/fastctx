//! The World's tools as a session sees them.
//!
//! Everything here is read by a model. It says what the model's working
//! environment is and how to act in it, in words the model already knows:
//! the user's machines, projects, sessions, colleagues, jobs. The design's
//! own words (World, resident, town) stay out.

use fastctx_hands::run::{Content, LONGEST_WAIT, window};
use serde_json::{Value, json};

/// The machines a session may run its scripts on, as its tools were listed:
/// the one it lives on where the accounts it works for may work there, and
/// the others they reach.
pub struct Machines {
    /// The machine the session lives on, where it may run there.
    pub here: Option<String>,
    /// The other machines it may work on.
    pub others: Vec<String>,
    /// Those of them their owners put in groups.
    pub groups: Vec<fastctx_types::world::MachineGroup>,
    pub collab: Option<fastctx_types::collab::Offered>,
    pub scratch: fastctx_types::scratch::Descriptions,
    /// Whether the session speaks to the user through `message_user`: a
    /// colleague's does, as its last words go to the agent that asked it.
    pub speaks: bool,
    pub media: bool,
    pub prepare_media: bool,
    pub computer_use: bool,
    /// For a colleague, the agent that asked it, which its
    /// `message_colleague` reaches.
    pub asker: Option<fastctx_types::Address>,
}

impl Machines {
    /// Every machine it may run on, by name.
    fn all(&self) -> Vec<String> {
        self.here.iter().cloned().chain(self.others.iter().cloned()).collect()
    }

    /// The machines as the description lists them, group by group.
    fn listed(&self) -> String {
        let describe = |name: &String| {
            self.scratch
                .get(name)
                .map(|path| fastctx_types::scratch::words::described(name, path))
                .unwrap_or_else(|| name.clone())
        };
        let names = self.all().iter().map(describe).collect::<Vec<_>>();
        let mut groups = self.groups.clone();
        for group in &mut groups {
            group.machines = group.machines.iter().map(describe).collect();
        }
        fastctx_types::world::listed(&names, &groups, None)
    }
}

/// What tells the host to list the tools again.
pub fn list_changed() -> Value {
    json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" })
}

/// A colleague may message its requester even without caller settings.
/// Only the original conversation can ask for a new colleague.
/// Writing files and going to other machines are commands in the shell
/// (`world-run.md`, `world-write.md`). `woken` says whether the World can
/// start a turn here when a job ends or an answer comes; elsewhere they come
/// with the answer of the next tool call. `codex` adds what a model calling
/// the tools from Codex's `exec` must set.
pub fn definitions(writes_off: bool, woken: bool, codex: bool, machines: Option<&Machines>) -> Value {
    let mut tools = vec![run_definition(writes_off, woken, codex, machines)];
    if codex && let Some(node) = machines.filter(|m| m.media) {
        tools.push(crate::session::media::definition());
        if woken && node.prepare_media {
            tools.push(crate::session::prepare::definition());
        }
        if woken && node.computer_use {
            tools.push(crate::session::desktop::definition());
        }
    }
    let colleague = machines.is_some_and(|machines| machines.asker.is_some());
    if colleague {
        tools.push(message_asker_definition(machines.is_some_and(|m| m.collab.is_some())));
    } else if let Some(collab) = machines.and_then(|machines| machines.collab.as_ref()) {
        if !collab.callees.is_empty() {
            tools.push(ask_colleague_definition(collab));
        }
        tools.push(message_colleague_definition());
    }
    // A node from before `message_user` was a colleague's alone says that
    // every session it started speaks; only a colleague is given it here.
    if colleague && machines.is_some_and(|machines| machines.speaks) {
        tools.push(message_user_definition());
    }
    for tool in &mut tools {
        // Claude Code counts UTF-16 code units here. An answer of BUDGET
        // units holds at most four times as many UTF-8 bytes, and no text
        // takes more UTF-16 units than UTF-8 bytes. Without this, Claude
        // Code 2.1.294 keeps 50,000 inline and saves the rest to a file.
        // Its tool search would otherwise show the model only these tools'
        // names, and `run` stands in for a shell whose description it
        // always saw.
        tool["_meta"] = json!({
            "anthropic/maxResultSizeChars": window::bytes(window::BUDGET),
            "anthropic/alwaysLoad": true,
        });
    }
    Value::Array(tools)
}

/// Which machines the session may run on and how a script names one, first
/// thing in the description, said the same way for every session; a model
/// that knows them reaches the right one by the user's words. Where the
/// session itself lives is not said (`world-run.md`, 脚本在哪台机器上跑).
fn opening(machines: Option<&Machines>) -> String {
    const NAMED: &str = "Each call takes exactly one `on MACHINE` command. Example: `on laptop cargo test`. For a script use a quoted here-document:\n    on laptop <<'RUN'\n    cd ~/app && cargo test\n    RUN\nChoose a listed machine by name. `fastctx nodes` shows availability.";
    let Some(machines) = machines else {
        return format!(
            "This tool runs a bash script on one of the user's machines; `fastctx nodes` lists them. {NAMED}"
        );
    };
    if machines.all().is_empty() {
        return "This tool runs a bash script on one of the user's machines, and the user has none connected to fastctx yet: nothing can run. When the work needs a shell, tell the user to connect a machine of theirs.".to_string();
    }
    format!("This tool runs a bash script on one of these machines: {}. {NAMED}", machines.listed())
}

fn run_definition(writes_off: bool, woken: bool, codex: bool, machines: Option<&Machines>) -> Value {
    let writing = if writes_off { "" } else { RUN_WRITING };
    let held = if woken { RUN_COMMANDS_HELD } else { "" };
    let ends = if woken { RUN_ENDS_WOKEN } else { RUN_ENDS_ASKED };
    let exec = if codex { RUN_EXEC } else { "" };
    let paths = run_paths(writes_off);
    let images = if codex && machines.is_some_and(|m| m.media) {
        "- Files on other machines are not local image paths. For image edits, show the references with fastctx view and image(block), then use the recent images in the conversation.\n"
    } else {
        ""
    };
    let properties = json!({
        "command": {
            "type": "string",
            "description": "The bash script to run: one `on MACHINE`, with the work inside it."
        },
        "wait": {
            "type": "integer",
            "minimum": 0,
            "maximum": LONGEST_WAIT.as_secs(),
            "description": WAIT_DESCRIPTION
        }
    });
    json!({
        "name": "run",
        "description": format!(
            "{exec}{}\n\n{RUN_SHELL}{RUN_START}\n{RUN_SHELL_REST}{ends}\n\nFiles:\n{paths}{RUN_FILES}{images}{writing}{RUN_COPY}\n\n{}\n\n{}\n\n{RUN_COMMANDS}{held}",
            opening(machines),
            run_on(writes_off),
            run_together(writes_off),
        ),
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": ["command"]
        },
        "annotations": {
            "title": "Run a bash script",
            "readOnlyHint": false,
            "destructiveHint": true,
            "idempotentHint": false,
            "openWorldHint": true
        }
    })
}

const RUN_SHELL: &str = "\
Shell:
- Each call starts a fresh Bash login shell in the selected machine's home, with empty stdin. The script arrives verbatim. Use a quoted here-document for inline code.
- GNU tools and `rg` are available, including in Git Bash on Windows. Prefix Windows programs with MSYS_NO_PATHCONV=1 for arguments like /FI or `cmd /c` to prevent path conversion.
";

const RUN_START: &str = "- Output combines stdout and stderr. Long results show both ends and the full output path.";

const RUN_SHELL_REST: &str = "\
- Use the machine's scratch directory for temporary files. Missing paths arrive with the first reply. Files persist across calls until the conversation is deleted.
- Keep dependent commands in one script. Independent calls may run concurrently. Programs can return images via kitty or iTerm2.
- `wait` limits how long the call waits, not the job's runtime. A longer job continues in the background. The reply lists its ID and output path. Set `wait` to 0 for immediate background execution.
";

/// Codex's Code Mode hands a nested call's whole answer to the script, but
/// the model sees only what the script prints, cut at the script's
/// `max_output_tokens` (10,000 by default, counted as UTF-8 bytes / 4). Only
/// the script's first-line pragma raises it: no setting or tool definition
/// can. 60,000 holds an answer of `window::BUDGET` units with what a script
/// adds around it; what it prints is recorded under the global tool output
/// limit that apply writes for the same budget (`world-view.md`). It leads
/// the description: a model writing the script reads the tool from its top.
const RUN_EXEC: &str = "\
In Code Mode, begin every `exec` script with `// @exec: {\"max_output_tokens\": 60000}` on its own first line. Put other settings like `yield_time_ms` in that JSON. Only printed results are visible, up to this limit.

";

const RUN_ENDS_WOKEN: &str = "\
- A job's exit status and last lines arrive automatically, even after the turn ends, unless `fastctx wait` already collected them. Replies list active jobs.";

const RUN_ENDS_ASKED: &str = "\
- Collect a job with `fastctx wait JOB` or read its exit status and last lines on the next tool call. Results cannot start a new turn. Replies list active jobs.";

const WAIT_DESCRIPTION: &str =
    "Seconds to wait for completion (default 15, maximum 600). Use 0 for an immediate job ID.";

/// The rule every command for files keeps, said once for all of them that
/// are on (`world-write.md`, `world-view.md`).
fn run_paths(writes_off: bool) -> &'static str {
    if writes_off {
        "- `fastctx view` and `fastctx copy` require absolute paths like /srv/app/main.rs or C:/Users/me/app/main.rs.\n"
    } else {
        "- `fastctx view`, `edit`, `write` and `fastctx copy` require absolute paths like /srv/app/main.rs or C:/Users/me/app/main.rs.\n"
    }
}

const RUN_FILES: &str = "\
- `fastctx view PATH...` shows numbered text, images, PDF pages as text, and Office documents including cells by address. Multiple files share the output budget. Start without ranges for an overview of a large file. Use ranges for complete sections:
    fastctx view /srv/app/src/main.rs /srv/app/README.md
    fastctx view --lines 120-180 /srv/app/src/main.rs
    fastctx view C:/Users/me/Pictures/chart.png
    fastctx view --pages 3-5 /srv/app/design.pdf
    fastctx view --image --pages 3 /srv/app/design.pdf
    fastctx view --sheet Sales --range B2:F40 C:/Users/me/q3.xlsx
  Ranges apply to every path. Use --lines for text or Word, --chars for a slice of each line, --pages for PDFs or slides and --image for PDF layout. Override detected text encoding with e.g. --encoding gbk.
";

const RUN_WRITING: &str = "\
- `edit PATH` changes a file with SEARCH/REPLACE blocks on standard input:
    edit /srv/app/app.ini <<'EOF'
    <<<<<<< SEARCH
    port = 8080
    =======
    port = 8081
    >>>>>>> REPLACE
    EOF
  SEARCH matches exactly once unless you pass `--all`. Blocks apply together or none do. Lengthen all three markers equally if they occur in the text.
- `write PATH` replaces the whole file from stdin (new files use UTF-8, `-n` omits the final newline). Both commands preserve encoding, BOM and line endings. Quote here-document delimiters to prevent shell expansion.
";

const RUN_COPY: &str = "\
- `fastctx copy SOURCE... DEST` copies files or directories. Use MACHINE:PATH for remote paths. End DEST with / to copy into a directory, required for multiple sources.";

/// `on` inside a script, which runs a command or a part of it on another
/// machine; with the World's write commands off, without the example that
/// writes there.
fn run_on(writes_off: bool) -> String {
    let write = if writes_off {
        ""
    } else {
        "\n    on server write /srv/app/config.json <<'EOF'\n    {\"port\": 8081}\n    EOF"
    };
    format!(
        "\
Inside the script, `on MACHINE command` passes stdin to that command. `on MACHINE` alone reads another script from stdin. Use a different delimiter for the nested script:
    on laptop cargo test --release{write}
    on server <<'EOF'
    cd /srv/app && tail -n 200 app.log | grep ERROR
    EOF
The remote command inherits script variables, functions and shell options, with its own PATH, HOME and LANG. Output and exit status flow back. A dropped connection leaves it running."
    )
}

/// The commands as programs a script combines; the example of piping into
/// `write` goes when the World's write commands are off.
fn run_together(writes_off: bool) -> String {
    let write = if writes_off { "" } else { "\n    python3 render.py | write /srv/app/config.json" };
    format!(
        "\
Combine `on` and Fastctx commands like other shell programs:
    fastctx view /srv/app/src/*.rs
    rg -l0 'TODO' /srv/app | fastctx view --files0-from -{write}
    for m in laptop server; do on \"$m\" df -h / & done; wait
    diff <(cat C:/work/app.ini) <(on server cat /srv/app/app.ini)"
    )
}

const RUN_COMMANDS: &str = "\
`fastctx w [ID...]` shows activity. `fastctx wait JOB...` collects results. `fastctx stop JOB...` stops jobs and their processes. `fastctx help` lists commands.";

const RUN_COMMANDS_HELD: &str = "
`fastctx project` lists project records. `fastctx plan` shows this conversation's plan.";

fn ask_colleague_definition(collab: &fastctx_types::collab::Offered) -> Value {
    // Which agent runs each callee is said only where one is not Codex's:
    // the description of Codex's alone stays as it was.
    let agents: Vec<Option<&str>> = collab.callees.iter().map(|callee| callee.agent.as_deref()).collect();
    let any_host = fastctx_types::collab_prompt::any_host(&agents);
    let lives = collab.callees.iter().map(|callee| {
        let lives = match &callee.lives_on {
            Some(lives_on) => format!("It lives on {lives_on}, the machine configured for this callee; it runs its scripts on the machines it may use, each one `on MACHINE`, as you do."),
            None => "It is another account's agent assisting the user: it runs its scripts on the user's machines, each one `on MACHINE`, as you do.".to_string(),
        };
        let account = callee.account.as_ref().map(|account| format!("It works for account {account}. ")).unwrap_or_default();
        let most = callee.at_once.map(|most| format!(" It works on at most {most} of your requests at once.")).unwrap_or_default();
        let runs = if any_host { fastctx_types::collab_prompt::runs_it(callee.agent.as_deref()) } else { "" };
        format!("{}: {}\n{runs}{account}{lives}{most}", callee.name, callee.use_when)
    }).collect::<Vec<_>>().join("\n\n");
    let limits = if collab.at_once.is_some() || collab.callees.iter().any(|callee| callee.at_once.is_some()) {
        let in_all = collab.at_once.map(fastctx_types::collab_prompt::ask_limit_in_all).unwrap_or_default();
        format!("\n{}{in_all}", fastctx_types::collab_prompt::ASK_LIMITS)
    } else {
        String::new()
    };
    let mut tool = json!({
        "name": "ask_colleague",
        "description": format!("{}{limits}\n\n{lives}\n\n{}", fastctx_types::collab_prompt::ask_description(&agents), collab.prompt).trim_end(),
        "inputSchema": {
            "type": "object",
            "properties": {
                "prompt": {
                    "type": "string",
                    "description": "What you need from the colleague, in your own words. It becomes the colleague's first message, word for word, under a line naming you."
                },
                "description": {
                    "type": "string",
                    "description": "A label for the task in three to eight words, shown beside the colleague in `fastctx w`."
                }
            },
            "required": ["prompt", "description"]
        },
        "annotations": {
            "title": "Ask a colleague",
            "readOnlyHint": false,
            "destructiveHint": false,
            "idempotentHint": false,
            "openWorldHint": true
        }
    });
    if collab.callees.len() > 1 {
        let names = collab.callees.iter().map(|callee| callee.name.clone()).collect::<Vec<_>>();
        tool["inputSchema"]["properties"]["callee"] = json!({ "type": "string", "enum": names,
            "description": "The callee's offered name, including its account when qualified." });
        tool["inputSchema"]["required"].as_array_mut().expect("required fields").push("callee".into());
    }
    tool
}

fn message_colleague_definition() -> Value {
    json!({
        "name": "message_colleague",
        "description": fastctx_types::collab_prompt::MESSAGE_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "to": {
                    "type": "string",
                    "description": "Conversation ID from `fastctx w`, such as codex-7f3a or codex-7f3a@laptop."
                },
                "message": {
                    "type": "string",
                    "description": "What to tell it, delivered word for word."
                }
            },
            "required": ["to", "message"]
        },
        "annotations": {
            "title": "Message a colleague",
            "readOnlyHint": false,
            "destructiveHint": false,
            "idempotentHint": false,
            "openWorldHint": true
        }
    })
}

/// Omit the destination for a one-way update to the requester.
fn message_asker_definition(can_address: bool) -> Value {
    let mut tool = message_colleague_definition();
    tool["inputSchema"]["required"] = json!(["message"]);
    let description = fastctx_types::collab_prompt::MESSAGE_ASKER_DESCRIPTION;
    if can_address {
        tool["description"] = json!(format!(
            "Omit `to` to reach your requester. {description} Use `to` for a follow-up to another existing conversation; its reply comes back automatically."
        ));
    } else {
        tool["inputSchema"]["properties"].as_object_mut().expect("message properties").remove("to");
        tool["description"] = json!(description);
        tool["annotations"]["title"] = json!("Message the agent that asked you");
    }
    tool
}

/// `message_user`, as a colleague reads it: the person whose words it
/// answers, while its work goes to the agent that asked it.
fn message_user_definition() -> Value {
    json!({
        "name": fastctx_types::voice::TOOL,
        "description": fastctx_types::voice::DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "message": {
                    "type": "string",
                    "description": "What the user reads, in Markdown."
                },
                "status": {
                    "type": "string",
                    "enum": ["reply", "info", "urgent"],
                    "description": "reply answers what the user just said; info and urgent are yours to start, urgent when they should know soon."
                },
                "attachments": {
                    "type": "array",
                    "maxItems": fastctx_types::voice::ATTACHMENTS_MOST,
                    "description": "Files shown with the message.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "machine": { "type": "string", "description": "The machine the file is on, as `on` names it." },
                            "path": { "type": "string", "description": "Its path there." }
                        },
                        "required": ["machine", "path"]
                    }
                }
            },
            "required": ["message", "status"]
        },
        "annotations": {
            "title": "Message the user",
            "readOnlyHint": false,
            "destructiveHint": false,
            "idempotentHint": false,
            "openWorldHint": false
        }
    })
}

/// Move potentially multi-megabyte media into the response without
/// serializing it into a fresh value at every level of the envelope.
pub fn result(content: Vec<Content>, is_error: bool) -> Value {
    let blocks = content
        .into_iter()
        .map(|block| {
            let (mut item, key, data) = match block {
                Content::Text(text) => (json!({"type":"text"}), "text", text),
                Content::Sample { mime, base64 } => {
                    let kind = if mime.starts_with("audio/") { "audio" } else { "image" };
                    (json!({"type":kind,"mimeType":mime}), "data", base64)
                }
                Content::Image { mime, base64 } => (json!({"type":"image","mimeType":mime}), "data", base64),
            };
            item[key] = Value::String(data);
            item
        })
        .collect();
    let mut answer = json!({"isError":is_error});
    answer["content"] = Value::Array(blocks);
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastctx_types::collab::{Offer, Offered};
    use fastctx_types::collab_presets::{Kind, REVIEW_DOES, SCOUT_DOES};
    use fastctx_types::collab_prompt::DEFAULT_PROMPT;

    fn offered(callees: Vec<Offer>, prompt: String) -> Offered {
        Offered { callees, prompt, at_once: Some(8) }
    }

    fn offer(name: &str, use_when: &str) -> Offer {
        Offer {
            name: name.into(),
            account: Some("me".into()),
            use_when: use_when.into(),
            agent: Some("codex".into()),
            lives_on: Some("laptop".into()),
            at_once: Some(4),
        }
    }

    /// What asking is stays said once, whatever the callees are; what each
    /// one does stands under its own name, and the reviewer alone reads as
    /// it did before presets but for where that sentence stands.
    #[test]
    fn each_callee_says_what_it_does_under_its_name() {
        let alone = offered(vec![offer("gpt", REVIEW_DOES)], DEFAULT_PROMPT.into());
        let tool = ask_colleague_definition(&alone);
        let said = tool["description"].as_str().unwrap();
        assert!(said.starts_with("Ask a colleague to take a piece of work"));
        assert!(said.contains(&format!("\n\ngpt: {REVIEW_DOES}\nIt works for account me. ")));
        assert!(said.ends_with(DEFAULT_PROMPT));
        assert_eq!(said.matches("It reviews code").count(), 1);
        assert!(tool["inputSchema"]["properties"].get("callee").is_none());

        let scout = Kind::Scout.prompt();
        let both = offered(
            vec![offer("gpt", REVIEW_DOES), offer("scout", SCOUT_DOES)],
            format!("gpt:\n{DEFAULT_PROMPT}\n\nscout:\n{scout}"),
        );
        let tool = ask_colleague_definition(&both);
        let said = tool["description"].as_str().unwrap();
        assert!(said.contains(&format!("\n\nscout: {SCOUT_DOES}\n")));
        assert!(said.ends_with(scout));
        assert_eq!(tool["inputSchema"]["properties"]["callee"]["enum"], json!(["gpt", "scout"]));
        if std::env::var_os("FASTCTX_SHOW_ASK").is_some() {
            println!("{said}");
        }

        // Where one is not Codex's, the opening names the agents among them
        // and each callee says which runs it.
        let mut mixed = vec![offer("gpt", REVIEW_DOES), offer("claude", REVIEW_DOES)];
        mixed[1].agent = Some("claude".into());
        let said = ask_colleague_definition(&offered(mixed, DEFAULT_PROMPT.into()))["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(said.starts_with("Ask a colleague to take a piece of work: an agent that does it on its own while you carry on, Codex or Claude run by Claude Code, as each callee below says."));
        assert!(said.contains(&format!("gpt: {REVIEW_DOES}\nIt runs in Codex. It works for account me.")));
        assert!(
            said.contains(&format!(
                "claude: {REVIEW_DOES}\nIt is Claude, run by Claude Code. It works for account me."
            ))
        );
        assert!(!ask_colleague_definition(&alone)["description"].as_str().unwrap().contains("run by Claude Code"));
        let mut mixed = vec![offer("gpt", REVIEW_DOES), offer("gem", REVIEW_DOES)];
        mixed[1].agent = Some("antigravity".into());
        let said = ask_colleague_definition(&offered(mixed, DEFAULT_PROMPT.into()))["description"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(said.contains("while you carry on, Codex or Gemini run by Antigravity, as each callee below says."));
        assert!(
            said.contains(&format!("gem: {REVIEW_DOES}\nIt is Gemini, run by Antigravity. It works for account me."))
        );

        // A preset of the account's own with no text of its own leaves nothing trailing.
        let own = offered(vec![offer("mine", "when I say")], String::new());
        let said = ask_colleague_definition(&own)["description"].as_str().unwrap().to_string();
        assert!(said.ends_with("at most 4 of your requests at once."));
        assert!(said.contains(
            "and the call says so. All of them together work on at most 8 of your requests at once.\n\nmine: "
        ));
    }
}
