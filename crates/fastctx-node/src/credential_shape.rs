//! Shared checks before text is handed to another model. These are a
//! precaution for recognizable formats, not a detector for every secret.

pub(crate) fn in_text(text: &str) -> bool {
    let mut scheme = false;
    for word in text.split(|c: char| !c.is_ascii_alphanumeric() && !"-_.+/".contains(c)).filter(|s| !s.is_empty()) {
        if looks_like_key(word) || (scheme && word.len() >= 8) {
            return true;
        }
        scheme = word.eq_ignore_ascii_case("bearer");
    }
    if !text.contains(['=', ':', '：']) {
        return false;
    }
    // Quoted object keys, headers and environment assignments use the
    // same field names but different punctuation and whitespace.
    if text.match_indices(['=', ':', '：']).any(|(at, _)| named(&text[..at])) {
        return true;
    }
    text.split("://").skip(1).any(|tail| {
        let end = tail.find(|c: char| c.is_whitespace() || "/?#\"'".contains(c)).unwrap_or(tail.len());
        tail[..end].split_once('@').is_some_and(|(login, _)| login.contains(':'))
    })
}

fn named(prefix: &str) -> bool {
    let trimmed = prefix.trim_end_matches(|c: char| c.is_whitespace() || "\"'\x60".contains(c));
    let word = trimmed.rsplit(|c: char| !c.is_alphanumeric() && c != '_' && c != '-').next().unwrap_or_default();
    if word.eq_ignore_ascii_case("key")
        && trimmed[..trimmed.len() - word.len()]
            .split_whitespace()
            .next_back()
            .is_some_and(|name| name.eq_ignore_ascii_case("api"))
    {
        return true;
    }
    [
        "password",
        "passwd",
        "api_key",
        "api-key",
        "apikey",
        "auth_token",
        "client_secret",
        "private_key",
        "authorization",
        "密码",
        "密钥",
        "口令",
    ]
    .iter()
    .any(|key| word.get(word.len().saturating_sub(key.len())..).is_some_and(|s| s.eq_ignore_ascii_case(key)))
}

/// How the keys of well-known services begin.
const PREFIXES: &[&str] = &[
    "sk-",
    "sk_live_",
    "rk_live_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xapp-",
    "hf_",
    "npm_",
    "AKIA",
    "ASIA",
    "AIza",
    "eyJ",
];
/// The shortest such key; shorter words with those beginnings are words.
const SHORTEST: usize = 20;

/// Whether `word` has the form of a well-known service's key.
pub(crate) fn looks_like_key(word: &str) -> bool {
    word.len() >= SHORTEST
        && PREFIXES.iter().any(|prefix| word.starts_with(prefix))
        && word.chars().all(|character| character.is_ascii_alphanumeric() || "-_.+/=".contains(character))
}
