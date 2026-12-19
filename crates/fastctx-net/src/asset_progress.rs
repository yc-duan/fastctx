//! Compare a desktop or mobile replica's marks with the hub. A missing
//! answer is never evidence that a library is up to date.

use fastctx_types::assets::{Reply, Request, TOPS_A_TIME, Top};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct Comparison {
    pub current: BTreeSet<String>,
    pub moved: Vec<Top>,
}

/// Older hubs return a full mark even when the generation and position
/// match. Only an explicit match lets the replica skip the change log.
pub async fn compare<'a, F>(
    marks: impl Iterator<Item = (&'a str, &'a str, u64)>,
    mut ask: impl FnMut(Request) -> F,
) -> Comparison
where
    F: Future<Output = Result<Reply, String>>,
{
    let marks: Vec<_> = marks.collect();
    let mut result = Comparison::default();
    for chunk in marks.chunks(TOPS_A_TIME) {
        let owners = chunk.iter().map(|&(owner, _, _)| owner.to_owned()).collect();
        let known = chunk.iter().map(|&(_, generation, change)| (generation.to_owned(), change)).collect();
        let Ok(Reply::Tops { tops, unchanged }) = ask(Request::Tops { owners, known }).await else { break };
        let by_name: HashMap<_, _> =
            chunk.iter().map(|&(owner, generation, change)| (owner, (generation, change))).collect();
        for position in unchanged {
            if let Some(&(owner, generation, _)) = chunk.get(usize::from(position))
                && !generation.is_empty()
            {
                result.current.insert(owner.to_owned());
            }
        }
        for top in tops {
            let Some(&(generation, change)) = by_name.get(top.owner.as_str()) else { continue };
            if !generation.is_empty() && generation == top.generation && change == top.top {
                result.current.insert(top.owner);
            } else {
                result.current.remove(&top.owner);
                result.moved.push(top);
            }
        }
    }
    result
}
