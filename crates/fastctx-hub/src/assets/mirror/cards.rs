//! Read only plan-summary records from the existing ordered conversation
//! stream. Pagination counts stream positions, so an arbitrary number of
//! intervening plans never turns one page into a scan of the whole history.

use super::{Assets, Record, State, decode_record, place_of, scopes};
use fastctx_content::v2::{Header, open};
use fastctx_types::AccountName;
use jiff::Timestamp;

const POSITIONS: u64 = 32;

pub(crate) fn earlier(
    assets: &Assets,
    account: &AccountName,
    opened: Timestamp,
    head: &Record,
    before: Option<u64>,
) -> Result<(Vec<Record>, Option<u64>), String> {
    let Some(place) = place_of(assets, account, opened, head)? else { return Ok((Vec::new(), None)) };
    let library = scopes::library(assets, &place.scope)?;
    let tail = library.stream_next(place.key(), place.stream).map_err(|e| e.to_string())?.unwrap_or(0);
    let end = before.unwrap_or(tail).min(tail);
    let start = end.saturating_sub(POSITIONS);
    // A drawing is the only possible second publication of the active
    // plan version. Inspect the preceding position before splitting a pair.
    let mut at = start.saturating_sub(1);
    let mut preceding = None;
    let mut found = Vec::new();
    while at < end {
        let frames = library
            .export_within(place.key(), place.stream, at, (end - at) as usize, 512 * 1024)
            .map_err(|e| e.to_string())?;
        if frames.is_empty() {
            return Ok((found, None));
        }
        for frame in frames {
            let header = Header::decode(&frame.header)?;
            if header.first >= end {
                return Ok((found, None));
            }
            for (offset, item) in open(&header, &frame.body)?.into_iter().enumerate() {
                if !(at..end).contains(&(header.first + offset as u64))
                    || item.kind != place.number
                    || item.record.item != place.item
                {
                    continue;
                }
                let State::Is { body, objects } = item.record.state else { continue };
                if objects.iter().any(|o| o.size > 128 * 1024) {
                    continue;
                }
                // A historical detached object may have been collected.
                // Never substitute another revision or the neighboring plan.
                let Ok(record) = decode_record(&library, body, &objects) else { continue };
                if record.metadata.kind == head.metadata.kind
                    && record.metadata.key == head.metadata.key
                    && record.metadata.version <= head.metadata.version
                    && !record.metadata.deleted
                {
                    if header.first + (offset as u64) < start {
                        preceding = Some(record);
                    } else {
                        found.push(record);
                    }
                }
            }
            let next = header.first + u64::from(header.count);
            if next <= at {
                return Err("the plan card cursor did not advance".into());
            }
            at = next;
        }
    }
    let mut boundary = start;
    if let Some(prior) = preceding
        && let Some(first) = found.first()
        && prior.body["version"] == first.body["version"]
    {
        boundary -= 1;
        found.insert(0, prior);
    }
    Ok((found, (boundary > 0).then_some(boundary)))
}
