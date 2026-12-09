//! Finding among names by what is typed: every word typed must be in the
//! name, case aside; a name that begins with it, or has a word that does,
//! comes before one that only holds it somewhere.

/// How well `text` answers `query`: none where a word of the query is not
/// in it, more for a better place. An empty query finds everything alike.
pub fn score(query: &str, text: &str) -> Option<u32> {
    let text = text.to_lowercase();
    let mut total = 0;
    for word in query.split_whitespace() {
        let word = word.to_lowercase();
        let at = text.find(&word)?;
        total += if at == 0 {
            4
        } else if text[..at].chars().next_back().is_some_and(|before| !before.is_alphanumeric()) {
            2
        } else {
            1
        };
    }
    Some(total)
}

/// The places of the texts that answer `query`, the best first; those
/// alike stay in the order they were given.
pub fn among<'a>(query: &str, texts: impl Iterator<Item = &'a str>) -> Vec<usize> {
    let mut found: Vec<(usize, u32)> =
        texts.enumerate().filter_map(|(at, text)| score(query, text).map(|score| (at, score))).collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    found.into_iter().map(|(at, _)| at).collect()
}
