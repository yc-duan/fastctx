//! The memory thread's dedicated stdio MCP server. There is no fallback
//! to the workbench connection or to a different account after a restart.

mod script;

use fastctx_client::Client;
use fastctx_types::{Call, Reply, ipc::Peer, layout::WorldDir, memories::TOOLS};
use serde_json::{Value, json};

pub fn run() -> anyhow::Result<()> {
    let grant = std::env::var("FASTCTX_ARCHIVE_GRANT")?;
    anyhow::ensure!(grant.len() == 64, "a memory assignment is required");
    let world = WorldDir::under(&fastctx_platform::fastctx_root()?);
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(fastctx_serve::restricted::serve(
        tools(),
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

fn tools() -> Vec<Value> {
    let [read, revise, remove, reply, browse, run, select, complete] = TOOLS;
    let number = json!({"type":"integer","minimum":1});
    let words = json!({"type":"string","minLength":1});
    let list = json!({"type":"array","items":words,"maxItems":12});
    let proof = json!({"type":"object","required":["passage","quote"],"additionalProperties":false,
        "properties":{"passage":number,"quote":words}});
    vec![
        json!({"name":read,
        "description":"Use topics for handles or terms for a directory search. An empty query lists the directory. Continue each query with start = next_start, including for multipart records.",
        "inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "topics":list,"terms":list,"start":{"type":"integer","minimum":0}
        }}}),
        json!({"name":revise,
        "description":"Save one revision immediately. Supply title and text to create, or topic to update. Omitted fields keep their previous values. Optional patch replaces a unique passage. Evidence is optional.",
        "inputSchema":{"type":"object","additionalProperties":false,

            "properties":{"topic":words,"title":words,"description":{"type":"string","description":"Lead with distinguishing symptoms and user wording in the first 36 characters. Cover the full scope, mechanisms and alternate names in up to 1536 UTF-8 bytes."},"section":words,"text":words,
                "patch":{"type":"object","additionalProperties":false,"required":["before","after"],
                    "properties":{"before":words,"after":{"type":"string"}}},
                "category":{"type":"string","enum":["lesson","preference","decision","handoff"],"description":"Use lesson for technical facts, rules, results and experience. Optional. Defaults to lesson for new articles."},
                "terms":list,"days":{"type":"integer","minimum":1,"maximum":3650,"description":"Only for handoff. Keep the stated time limit in the article too. Count actual days from the cited source, e.g. 3 for three days. Omit to keep an existing deadline."},
                "expires_from":{"type":"integer","minimum":1,"description":"With days, the passage number cited in evidence that gives the duration."},
                "evidence":{"type":"array","items":proof},
                "keep_quotes":{"type":"array","description":"Optional one-based original citations for this topic. All are retained by default. Only provide this when removing obsolete evidence, keeping sources for every unchanged detail.","items":number},
                "inherit":{"type":"array","description":"Carry over quotations by number when separating subjects.",
                    "items":{"type":"object","additionalProperties":false,"required":["topic","quotes"],
                      "properties":{"topic":words,"quotes":{"type":"array","items":number,"minItems":1}}}},
                "absorb":{"type":"array","items":words,"maxItems":12,"description":"Merge the named articles and retain their quotations."}
            }}}),
        json!({"name":remove,"description":"Remove an article from the selected archive by its topic handle. The original source stays available.",
            "inputSchema":{"type":"object","required":["topic"],"additionalProperties":false,"properties":{"topic":words}}}),
        json!({"name":reply,"description":"Reply to a pending owner message by id. Only that signed-in owner receives the reply.",
            "inputSchema":{"type":"object","required":["id","text"],"additionalProperties":false,"properties":{"id":words,"text":words}}}),
        json!({"name":browse,"description":"During migration originals lists available classic sources, original takes its key as note. Read live sources. archives lists authorized projects. chats lists private conversations (optional project filter). messages takes chat, optional speaker, pattern (regex), from or until (ISO), start or returned cursor. notes lists classic notes here or in a chat. note reads by note name. plan reads the chat's current plan as context only. For other pages pass next_start as start, also version for a document.",
        "inputSchema":{"type":"object","required":["kind"],"additionalProperties":false,"properties":{
          "kind":{"type":"string","enum":["archives","chats","messages","notes","note","plan","originals","original"]},"chat":words,"note":words,"project":words,
          "start":{"type":"integer","minimum":0},"cursor":number,"limit":number,"version":words,
          "speaker":{"type":"string","enum":["user","assistant"]},"from":words,"until":words,"pattern":words
        }}}),
        json!({"name":select,"description":"Select the archive to read or edit. Use personal or a project id from the catalogue. Does not change or consume sources.",
            "inputSchema":{"type":"object","required":["key"],"additionalProperties":false,"properties":{"key":words}}}),
        json!({"name":complete,"description":"Declare the entire migration finished now. This permanently switches to normal memory. Save all intended revisions first. Only available during migration.",
            "inputSchema":{"type":"object","properties":{},"additionalProperties":false}}),
        json!({"name":run,"description":"Run JavaScript inside the archive. Use print(value), read(args), browse(args), chats(filter), messages(chat, filter), search(RegExp, filter), around(chat,index,before,after), notes(filter), note(name, chat?), plan(chat), originals(), original(key). Edits: revise(fields), remove(topic), selectArchive(key). Each write commits immediately. The iterators page automatically. No OS access. Example: for (const hit of search(/backup/i, {speaker:'user'})) print(hit). Return selected sources with passage numbers to cite them.",
            "inputSchema":{"type":"object","required":["code"],"additionalProperties":false,"properties":{"code":words}}}),
    ]
}
