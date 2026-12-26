//! A dedicated, ephemeral app-server thread. Its only requests after
//! discovery are calls to the packaged Computer Use skill; no model turn
//! or desktop application's private transport is involved.

use super::{permission::Access, registration::App};
use fastctx_platform::Child;
use fastctx_types::desktop::Issue;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Read as _, Write as _},
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct Client {
    app: App,
    child: Child,
    input: io::PipeWriter,
    output: BufReader<io::PipeReader>,
    thread: String,
    next: u64,
}

impl Drop for Client {
    fn drop(&mut self) {
        if self.child.kill().is_ok() {
            let _ = self.child.wait();
        }
    }
}

impl Client {
    pub(super) fn connect(dir: &Path) -> Result<Self, Issue> {
        let app = App::current()?;
        let (mut child, config) = app.launch(dir)?;
        let mut err = child.stderr.take().ok_or(Issue::Unavailable)?;
        std::thread::Builder::new()
            .name("desktop diagnostics".into())
            .spawn(move || {
                let _ = io::copy(&mut err, &mut io::sink());
            })
            .map_err(|_| Issue::Unavailable)?;
        let mut client = Self {
            app,
            input: child.stdin.take().ok_or(Issue::Unavailable)?,
            output: BufReader::new(child.stdout.take().ok_or(Issue::Unavailable)?),
            child,
            thread: String::new(),
            next: 0,
        };
        client.ask("initialize",json!({"clientInfo":{"name":"fastctx","title":"Fastctx","version":env!("CARGO_PKG_VERSION")},"capabilities":{}}),None)?;
        client.send(json!({"method":"initialized","params":{}}))?;
        let user = client.ask("account/read", json!({"refreshToken":false}), None)?;
        if user.get("account") != Some(&Value::Null) {
            return Err(Issue::Denied);
        }
        let thread = client.ask("thread/start", json!({"ephemeral":true,"cwd":dir,"config":config}), None)?;
        client.thread = thread["thread"]["id"].as_str().ok_or(Issue::Unavailable)?.to_string();
        let start = Instant::now();
        loop {
            let inventory =
                client.ask("mcpServerStatus/list", json!({"threadId":client.thread,"detail":"full"}), None)?;
            if inventory["data"]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|s| s["name"] == "node_repl" && s["tools"].get("js").is_some()))
            {
                break;
            }
            if start.elapsed() > Duration::from_secs(9) {
                return Err(Issue::Enable);
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        client.js(r#"if (!globalThis.sky) { const { sky } = await import("@oai/sky"); globalThis.sky = sky; } nodeRepl.write(JSON.stringify({platform:sky.target}));"#,None).and_then(|(v,_)|if v["platform"]=="windows"{Ok(())}else{Err(Issue::WindowsOnly)})?;
        Ok(client)
    }

    pub(super) fn signed_in(&self) -> Result<(), Issue> {
        self.app.signed_in()
    }

    pub(super) fn valid(&self) -> bool {
        self.app.valid()
    }

    fn send(&mut self, value: Value) -> Result<(), Issue> {
        let mut bytes = serde_json::to_vec(&value).map_err(|_| Issue::Unavailable)?;
        bytes.push(b'\n');
        self.input.write_all(&bytes).and_then(|()| self.input.flush()).map_err(|_| Issue::Unavailable)
    }

    fn ask(&mut self, method: &str, params: Value, permit: Option<Access<'_>>) -> Result<Value, Issue> {
        self.next += 1;
        self.send(json!({"id":self.next,"method":method,"params":params}))?;
        let mut confirmations = 0;
        let mut refused = None;
        loop {
            let mut line = Vec::new();
            self.output.by_ref().take(16 << 20).read_until(b'\n', &mut line).map_err(|_| Issue::Unavailable)?;
            if !line.ends_with(b"\n") {
                return Err(Issue::Unavailable);
            }
            let msg = serde_json::from_slice::<Value>(&line).map_err(|_| Issue::Unavailable)?;
            let Some(id) = msg.get("id") else { continue };
            if let Some(name) = msg["method"].as_str() {
                let q = &msg["params"];
                if name != "mcpServer/elicitation/request" {
                    self.send(json!({"id":id,"error":{"code":-32601,"message":"No other client actions"}}))?;
                    return Err(Issue::Denied);
                }
                confirmations += 1;
                let decision = permit
                    .as_ref()
                    .filter(|_| confirmations <= 4 && refused.is_none())
                    .ok_or(Issue::Denied)
                    .and_then(|access| access.authorize(&self.app, &self.thread, q));
                if let Err(why) = decision {
                    self.send(json!({"id":id,"result":{"action":"decline","content":null}}))?;
                    // Drain this RPC before allowing another app to use the client.
                    refused.get_or_insert(why);
                    if confirmations > 4 {
                        return Err(Issue::Denied);
                    }
                } else {
                    self.send(json!({"id":id,"result":{"action":"accept","content":{}}}))?;
                }
            } else if id == self.next {
                if let Some(reason) = refused {
                    return Err(reason);
                }
                return msg.get("result").cloned().ok_or(Issue::Unavailable);
            }
        }
    }

    pub(super) fn js(
        &mut self,
        code: &str,
        permit: Option<Access<'_>>,
    ) -> Result<(Value, Option<(String, String)>), Issue> {
        let result = self.ask(
            "mcpServer/tool/call",
            json!({
                "threadId":self.thread,"server":"node_repl","tool":"js","arguments":{"code":code}
            }),
            permit,
        )?;
        let mut text = None;
        let mut image = None;
        for item in result["content"].as_array().ok_or(Issue::Unavailable)? {
            if item["type"] == "image" {
                if image.is_some() {
                    return Err(Issue::Changed);
                }
                image = Some((
                    item["mimeType"].as_str().ok_or(Issue::Unavailable)?.to_owned(),
                    item["data"].as_str().ok_or(Issue::Unavailable)?.to_owned(),
                ));
            } else if let Some(content) = item["text"].as_str() {
                if result["isError"] == true {
                    return Err(if content.contains("active request") {
                        Issue::Busy
                    } else if content.contains("native pipe") {
                        Issue::StartApp
                    } else if content.contains("stopped") || content.contains("turn ended") {
                        Issue::Cancelled
                    } else if content.contains("FX_CHANGED") {
                        Issue::Changed
                    } else if content.contains("FX_AGAIN") {
                        Issue::ObserveAgain
                    } else {
                        Issue::Unavailable
                    });
                }
                if let Ok(v) = serde_json::from_str::<Value>(content) {
                    text = Some(v);
                }
            }
        }
        if result["isError"] == true {
            return Err(Issue::Unavailable);
        }
        Ok((text.ok_or(Issue::Unavailable)?, image))
    }
}
