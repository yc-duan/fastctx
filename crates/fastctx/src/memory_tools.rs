//! The memory thread's dedicated stdio MCP server. There is no fallback
//! to the workbench connection or to a different account after a restart.

mod editing;
mod script;

use fastctx_client::Client;
use fastctx_types::{Call, Reply, ipc::Peer, layout::WorldDir, memories::TOOLS};
use serde_json::{Value, json};

/// The same installed executable serves an isolated background process.
/// In particular a text-only role can never fall through to world tools.
pub fn acp(root: &std::path::Path) -> anyhow::Result<()> {
    let id = std::env::var("FASTCTX_BACKGROUND_ID")?;
    anyhow::ensure!(id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()), "invalid task identity");
    if std::env::var_os("FASTCTX_ARCHIVE_GRANT").is_none() {
        return tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(
            fastctx_serve::restricted::serve(Vec::new(), |_, _| async { Err("no tools for this assignment".into()) }),
        );
    }
    let ready = root.join("cache").join("background").join(id).join("archive-ready");
    fastctx_platform::atomic::publish_new(&ready, b"ready", fastctx_platform::Permissions::Private)?;
    run()
}

pub fn run() -> anyhow::Result<()> {
    let grant = std::env::var("FASTCTX_ARCHIVE_GRANT")?;
    anyhow::ensure!(grant.len() == 64, "a memory assignment is required");
    let world = WorldDir::under(&fastctx_platform::fastctx_root()?);
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(fastctx_serve::restricted::serve(
        tools(std::env::var("FASTCTX_ARCHIVE_ROLE").as_deref() == Ok("dream")),
        move |tool, input| {
            let (grant, world) = (grant.clone(), world.clone());
            async move {
                let text = if tool == "run" {
                    let code = input["code"]
                        .as_str()
                        .filter(|s| s.len() <= 64 * 1024)
                        .ok_or("supply a JavaScript program of at most 64 KiB")?
                        .to_owned();
                    script::evaluate(world, grant, code).await?
                } else {
                    request(&world, grant, tool, input).await?
                };
                Ok(vec![json!({"type":"text","text":text})])
            }
        },
    ))
}

async fn request(world: &WorldDir, grant: String, tool: String, input: Value) -> Result<String, String> {
    let mut client = Client::connect(world, Peer::Command { resident: None, session: None })
        .await
        .map_err(|_| "the assigning node is no longer connected")?;
    match client.call(Call::ArchiveTool { grant, tool, input }).await {
        Ok(Reply::Recalled { text }) => Ok(text),
        Ok(_) => Err("unexpected archive result".into()),
        Err(e) => Err(e.to_string()),
    }
}

fn tools(dream: bool) -> Vec<Value> {
    use fastctx_types::memories::directory::{DESCRIPTION_CHARS, NAME_CHARS};
    let [read, revise, remove, reply, browse, run, select, complete, ..] = TOOLS;
    let number = json!({"type":"integer","minimum":1});
    let words = json!({"type":"string","minLength":1});
    let list = json!({"type":"array","items":words});
    let mut tools = vec![
        json!({"name":read,
        "description":"Use topic for numbered lines with optional start_line, end_line and the returned next_offset as offset. Use archives:true to list scopes. Use suggestions:true for pending findings. Use topics for handles or terms for a directory search. An empty query lists the directory. Continue each query with start = next_start, including for multipart records.",
        "inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "topic":words,"start_line":number,"end_line":number,"offset":{"type":"integer","minimum":0},"archives":{"type":"boolean"},"topics":list,"terms":list,"suggestions":{"type":"boolean"},"start":{"type":"integer","minimum":0}
        }}}),
        json!({"name":revise,
        "description":"Save an article immediately. Create with title, description and text. To revise, give the existing topic and the fields that change. Use text for a coherent rewrite or patch for one unique passage.",
        "inputSchema":{"type":"object","additionalProperties":false,

            "properties":{"topic":words,"title":{"type":"string","minLength":1,"maxLength":NAME_CHARS,"description":"Name the durable subject, not this change."},
                "description":{"type":"string","maxLength":DESCRIPTION_CHARS,"description":"One short sentence about the article, followed by exact search terms for rg. The entire line fits in 80 characters."},
                "about_owner":{"type":"boolean","description":"Mark the single personal introduction to the owner. Use only in the personal archive."},"text":{"type":"string","minLength":1,"description":"The finished Markdown article as you would write it today, with corrections integrated throughout."},
                "patch":{"type":"object","additionalProperties":false,"required":["before","after"],
                    "properties":{"before":words,"after":{"type":"string"}}},
                "category":{"type":"string","enum":["lesson","preference","decision","handoff"],"description":"Use lesson for technical facts, rules, results and experience. Optional. Defaults to lesson for new articles."},
                "absorb":{"type":"array","items":words,"description":"Merge the named articles into this one. Omit absorb to leave other articles in place."}
            }}}),
        json!({"name":remove,"description":"Remove an article from the selected archive by its topic handle.",
            "inputSchema":{"type":"object","required":["topic"],"additionalProperties":false,"properties":{"topic":words}}}),
        json!({"name":reply,"description":"Reply to a pending owner message by id. Only that signed-in owner receives the reply.",
            "inputSchema":{"type":"object","required":["id","text"],"additionalProperties":false,"properties":{"id":words,"text":words}}}),
        json!({"name":browse,"description":"During migration originals lists available classic sources, original takes its key as note. Read live sources. archives lists authorized projects. chats lists private conversations (optional project filter). messages takes chat, optional speaker, pattern (regex), from or until (ISO), start or returned cursor. notes lists classic notes here or in a chat. note reads by note name. plan reads the chat's current plan as context only. For other pages pass next_start as start, also version for a document.",
        "inputSchema":{"type":"object","required":["kind"],"additionalProperties":false,"properties":{
          "kind":{"type":"string","enum":["archives","chats","messages","notes","note","plan","originals","original"]},"chat":words,"note":words,"project":words,
          "start":{"type":"integer","minimum":0},"cursor":number,"limit":number,"version":words,
          "speaker":{"type":"string","enum":["user","requester","assistant"],"description":"A requester is the agent assigning work, not the user."},"from":words,"until":words,"pattern":words
        }}}),
        json!({"name":select,"description":"Select the archive to read or edit. Use personal or a project id from the catalogue. Does not change or consume sources.",
            "inputSchema":{"type":"object","required":["key"],"additionalProperties":false,"properties":{"key":words}}}),
        json!({"name":complete,"description":"Declare the entire migration finished now. This permanently switches to normal memory. Save all intended revisions first. Only available during migration.",
            "inputSchema":{"type":"object","properties":{},"additionalProperties":false}}),
        json!({"name":run,"description":"Run JavaScript inside the archive. Use print(value), read(args), browse(args), chats(filter), messages(chat, filter), search(RegExp, filter), around(chat,index,before,after), notes(filter), note(name, chat?), plan(chat), originals(), original(key). Edits: revise(fields), remove(topic), selectArchive(key). Each write commits immediately. The iterators page automatically. No OS access. Example: for (const hit of search(/backup/i, {speaker:'user'})) print(hit).",
            "inputSchema":{"type":"object","required":["code"],"additionalProperties":false,"properties":{"code":words}}}),
    ];
    editing::extend(&mut tools, dream);
    tools
}
