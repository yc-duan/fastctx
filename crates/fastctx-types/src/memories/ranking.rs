//! Retrieval is local. Match words, identifiers and CJK bigrams without
//! requiring another provider or a model call on the user's critical path.

use super::Entry;
use jiff::Timestamp;
use std::collections::{HashMap, HashSet};

fn terms(text: &str, mut found: impl FnMut(&str)) {
    let mut start = 0;
    let mut prior = None;
    for (position, c) in text.char_indices() {
        let cjk = matches!(c, '\u{3400}'..='\u{9fff}' | '\u{3040}'..='\u{30ff}' | '\u{ac00}'..='\u{d7a3}');
        if c.is_alphanumeric() && !cjk {
            prior = None;
            continue;
        }
        if position - start >= 2 {
            found(&text[start..position]);
        }
        start = position + c.len_utf8();
        if cjk && let Some(a) = prior {
            found(&text[a..start]);
        }
        prior = cjk.then_some(position);
    }
    if text.len() - start >= 2 {
        found(&text[start..]);
    }
}

/// Document frequencies are needed only for words in this query. No
/// index of private memory or secondary model is persisted on the device.
struct Words {
    ids: HashMap<String, usize>,
    frequency: Vec<usize>,
}

// Even a lowercase expansion of the longest accepted query has fewer
// than 32,768 terms. Use the high bit for the more informative title.
const TITLE: u16 = 1 << 15;
impl Words {
    fn new(text: &str) -> Self {
        let mut ids = HashMap::new();
        terms(text, |word| {
            if !ids.contains_key(word) {
                ids.insert(word.to_owned(), ids.len());
            }
        });
        Self { frequency: vec![0; ids.len()], ids }
    }

    fn in_entry(&mut self, title: &str, body: &str) -> Vec<u16> {
        let mut used = HashSet::new();
        let mut hits = Vec::new();
        for (text, weight) in [(title, TITLE), (body, 0)] {
            terms(text, |word| {
                if let Some(&id) = self.ids.get(word)
                    && used.insert(id)
                {
                    self.frequency[id] += 1;
                    hits.push((id as u16) | weight);
                }
            });
        }
        hits
    }
}

/// Keep query hits, not the matching articles. Each article can be
/// released after evaluation. Rarity is computed across the entire scope.
pub struct Ranking {
    literal: String,
    words: Words,
    count: usize,
    candidates: Vec<Candidate>,
}

struct Candidate {
    id: u64,
    at: Timestamp,
    exact: bool,
    hits: Vec<u16>,
}

impl Ranking {
    pub fn new(query: &str) -> Self {
        let literal: String = query.trim().chars().take(8192).flat_map(char::to_lowercase).collect();
        let words = Words::new(&literal);
        Self { literal, words, count: 0, candidates: Vec::new() }
    }

    pub fn add(&mut self, entry: &Entry) {
        self.count += 1;
        let mut candidate = Candidate { id: entry.id, at: entry.changed, exact: false, hits: Vec::new() };
        if !self.literal.is_empty() {
            let title = format!("{} {} {} {}", entry.title, entry.description, entry.section, entry.terms.join(" "))
                .to_lowercase();
            let mut body = entry.text.to_lowercase();
            for source in &entry.evidence {
                body.push(' ');
                body.push_str(&source.quote.to_lowercase());
            }
            candidate.exact = title.contains(&self.literal) || body.contains(&self.literal);
            candidate.hits = self.words.in_entry(&title, &body);
            if !candidate.exact && candidate.hits.is_empty() {
                return;
            }
        }
        self.candidates.push(candidate);
    }

    pub fn finish(self) -> Vec<u64> {
        let mut matches: Vec<_> = self
            .candidates
            .into_iter()
            .map(|entry| {
                let mut affinity = usize::from(entry.exact) * 24;
                for hit in entry.hits {
                    let weight = if hit & TITLE != 0 { 4 } else { 1 };
                    let ratio = self.count / self.words.frequency[usize::from(hit & !TITLE)];
                    affinity += weight * (1 + ratio.ilog2() as usize);
                }
                (affinity, entry.at, entry.id)
            })
            .collect();
        matches.sort_unstable_by(|a, b| b.cmp(a));
        matches.into_iter().map(|(_, _, id)| id).collect()
    }
}
