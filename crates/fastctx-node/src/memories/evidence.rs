//! Apply exclusions before text leaves the source computer.

use fastctx_types::memories::{Evidence, source::Passage};

pub(super) fn cite(passage: &Passage, quote: &str) -> Option<Evidence> {
    let quote = quote.trim();
    if quote.is_empty() || quote.len() > 1000 || !passage.text.contains(quote) || private(quote) {
        return None;
    }
    Some(Evidence { quote: quote.to_owned(), ..passage.evidence.clone() })
}

pub(super) fn private(text: &str) -> bool {
    if crate::credential_shape::in_text(text) {
        return true;
    }
    let value = text.to_ascii_lowercase();
    [
        "-----begin ",
        "authorization: bearer ",
        "api_key=",
        "api_key:",
        "password=",
        "password:",
        "access_token",
        "refresh_token",
        "sk-proj-",
        "sk-ant-",
        "github_pat_",
        "ghp_",
        "私钥",
        "密码是",
        "口令是",
        "=== user ===",
        "=== history ===",
        "=== project ===",
        "=== memory ===",
        "=== from fastctx",
    ]
    .iter()
    .any(|pattern| value.contains(pattern))
}

pub(super) fn opted_out(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "不要记住",
        "不要存入记忆",
        "不要加入记忆",
        "不要写入记忆",
        "别记住",
        "不必记住",
        "不用记住",
        "don't remember this",
        "do not remember this",
        "don't save this to memory",
        "do not save this to memory",
        "keep this out of memory",
        "off the record",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase))
}
