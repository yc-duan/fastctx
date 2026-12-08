//! What a relayed server's tool answered, as this server answers its host:
//! its text as it is, its images given within what the host shows, and what
//! the host could not take in told in a line. Shortening to the host's
//! budget follows as for any answer (`crate::answer::Answer::bound`).

use base64::Engine as _;
use fastctx_hands::run::Content;
use fastctx_hands::run::allowance::Allowance;
use fastctx_hosts::stdio_rpc::Unanswered;
use serde_json::Value;

use crate::answer::Answer;

/// The answer of a call of the tool `tool` of the server `server`.
pub(crate) fn answer(server: &str, tool: &str, result: Result<Value, Unanswered>, allowance: Allowance) -> Answer {
    let result = match result {
        Ok(result) => result,
        Err(Unanswered::Rpc { message, .. }) => {
            return Answer::error(format!("the MCP server {server} refused the call of {tool}: {message}"));
        }
        Err(Unanswered::Refused(why)) => {
            return Answer::error(format!("the MCP server {server} did not take the call of {tool}: {why}"));
        }
        Err(Unanswered::Stopped(why)) => {
            return Answer::error(format!(
                "the MCP server {server} gave no answer to the call of {tool}, so whether it acted is not known: {why}"
            ));
        }
    };
    let mut content: Vec<Content> =
        result["content"].as_array().into_iter().flatten().map(|block| of(block, allowance)).collect();
    // Its structured answer follows, where its text does not hold it already.
    if let Some(structured) = result.get("structuredContent").filter(|structured| !structured.is_null()) {
        let held = content.iter().any(|block| {
            matches!(block, Content::Text(text) if serde_json::from_str::<Value>(text).ok().as_ref() == Some(structured))
        });
        if !held {
            content.push(Content::Text(serde_json::to_string_pretty(structured).unwrap_or_default()));
        }
    }
    if content.is_empty() {
        content.push(Content::Text("(the tool answered with nothing)".to_owned()));
    }
    let mut answer = Answer::text(String::new(), result["isError"].as_bool().unwrap_or(false));
    answer.content = content;
    answer
}

fn of(block: &Value, allowance: Allowance) -> Content {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    match block["type"].as_str().unwrap_or_default() {
        "text" => Content::Text(text(&block["text"])),
        "image" => image(&text(&block["mimeType"]), &text(&block["data"]), allowance),
        "audio" => Content::Text(format!("({} audio, not shown)", text(&block["mimeType"]))),
        "resource_link" => Content::Text(format!("=== resource {} ===", text(&block["uri"]))),
        "resource" => {
            let resource = &block["resource"];
            let (uri, mime) = (text(&resource["uri"]), text(&resource["mimeType"]));
            if let Some(body) = resource["text"].as_str() {
                Content::Text(format!("=== resource {uri} ===\n{body}"))
            } else if mime.starts_with("image/") {
                image(&mime, &text(&resource["blob"]), allowance)
            } else {
                Content::Text(format!("=== resource {uri} ({mime}, not shown) ==="))
            }
        }
        other => Content::Text(format!("(a {other} block, not shown)")),
    }
}

/// An image, given as it is where the host shows it so, else made fit.
fn image(mime: &str, base64: &str, allowance: Allowance) -> Content {
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(base64) else {
        return Content::Text(format!("(a {mime} image that is not valid base64, not shown)"));
    };
    let shown_as_is = matches!(mime, "image/png" | "image/jpeg" | "image/webp");
    if shown_as_is && bytes.len() <= allowance.image_bytes {
        return Content::Image { mime: mime.to_owned(), base64: base64.to_owned() };
    }
    match fastctx_hands::image::fit::fit(&bytes, mime, allowance.image_bytes) {
        Ok(fitted) => Content::Image {
            mime: fitted.mime.to_owned(),
            base64: base64::engine::general_purpose::STANDARD.encode(&fitted.bytes),
        },
        Err(why) => Content::Text(format!("(a {mime} image of {} bytes, not shown: {why})", bytes.len())),
    }
}
