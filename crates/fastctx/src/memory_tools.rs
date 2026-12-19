//! The memory thread's dedicated stdio MCP server. There is no fallback
//! to the workbench connection or to a different account after a restart.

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
                let mut client = Client::connect(&world, Peer::Command { resident: None, session: None })
                    .await
                    .map_err(|_| "the assigning node is no longer connected")?;
                let call = Call::ArchiveTool { grant, tool, input };
                match client.call(call).await {
                    Ok(Reply::Recalled { text }) => Ok(vec![json!({"type":"text","text":text})]),
                    Ok(_) => Err("unexpected archive result".into()),
                    Err(e) => Err(e.to_string()),
                }
            }
        },
    ))
}

fn tools() -> Vec<Value> {
    let [read, revise, finish] = TOOLS;
    let number = json!({"type":"integer","minimum":1});
    let words = json!({"type":"string","minLength":1});
    let list = json!({"type":"array","items":words,"maxItems":12});
    let proof = json!({"type":"object","required":["passage","quote"],"additionalProperties":false,
        "properties":{"passage":number,"quote":words}});
    vec![
        json!({"name":read,
        "description":"Use topics for handles or terms for a directory search. An empty query lists the directory. Read a wake separately to recover its passages. Continue each query with start = next_start, including for multipart records.",
        "inputSchema":{"type":"object","additionalProperties":false,"properties":{
            "topics":list,"terms":list,"wake":number,"start":{"type":"integer","minimum":0}
        }}}),
        json!({"name":revise,
        "description":"Create a topic by omitting topic, or update a fully read topic. Use text for the whole article or patch for one unique passage. Cite source passages in evidence.",
        "inputSchema":{"type":"object","additionalProperties":false,
            "required":["title","category"],
            "properties":{"topic":words,"title":words,"description":{"type":"string","description":"Lead with distinguishing symptoms and user wording in the first 36 characters. Cover the full scope, mechanisms and alternate names in up to 1536 UTF-8 bytes."},"section":words,"text":words,
                "patch":{"type":"object","additionalProperties":false,"required":["before","after"],
                    "properties":{"before":words,"after":{"type":"string"}}},
                "category":{"type":"string","enum":["lesson","preference","decision","handoff"],"description":"Use lesson for technical facts, rules, results and experience. A preference or decision needs direct user words. Only a temporary handoff expires."},
                "terms":list,"days":{"type":"integer","minimum":1,"maximum":3650,"description":"Only for handoff. Keep the stated time limit in the article too. Count actual days from the cited source, e.g. 3 for three days. Omit to keep an existing deadline."},
                "expires_from":{"type":"integer","minimum":1,"description":"With days, the passage number cited in evidence that gives the duration."},
                "evidence":{"type":"array","items":proof,"maxItems":128},
                "keep_quotes":{"type":"array","description":"Optional one-based original citations for this topic. All are retained by default. Only provide this when removing obsolete evidence, keeping sources for every unchanged detail.","items":number,"maxItems":128},
                "inherit":{"type":"array","description":"Use specific original citations from another topic you have read in this scope when separating subjects.",
                    "items":{"type":"object","additionalProperties":false,"required":["topic","quotes"],
                      "properties":{"topic":words,"quotes":{"type":"array","items":number,"minItems":1,"maxItems":128}}},"maxItems":12},
                "absorb":{"type":"array","items":words,"maxItems":12,"description":"Retire the named notes or fully read topics incorporated here. Cite each pending note. Existing articles keep their citations."}
            }}}),
        json!({"name":finish,
            "description":"Acknowledge fully examined wake numbers from the latest pending_wakes, including those with no changes. This closes their revisions.",
            "inputSchema":{"type":"object","additionalProperties":false,"required":["wakes"],
                 "properties":{"wakes":{"type":"array","items":number,"minItems":1,"maxItems":32}}}}),
    ]
}
